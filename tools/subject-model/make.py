#!/usr/bin/env python3
"""Makes NeoSet's subject model from the file its author publishes.

    python3 -I make.py BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx subject-precise-2.onnx.gz

The original is BiRefNet (general use, Swin-T) by Peng Zheng and others, MIT license. What changes:

- The twenty deformable convolutions are left out as graphs, because NeoSet computes them itself
  (crates/neosubject/src/network.rs). Their kernels stay, with the normalization that follows them
  worked in.
- Every large weight is stored as a whole number from -127 to 127 times a step of its own for each
  output of the layer. The engine multiplies it back when it loads the file and computes with
  32-bit numbers as before.
- The file is packed with gzip. Unpacked, it is an ordinary ONNX file.

The same input gives the same output, byte for byte, on every computer: `requirements.txt` pins the
packages, and nothing here depends on the processor.
"""

import hashlib
import re
import sys

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper
from zlib_ng import zlib_ng

ORIGINAL = "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333"

# Goes into the file, so that it says itself what it is.
ABOUT = """BiRefNet (general use, Swin-T, epoch 232) by Peng Zheng and others, https://github.com/ZhengPeng7/BiRefNet,
made smaller for NeoSet, https://github.com/thelinx3r/neo (tools/subject-model).

MIT License

Copyright (c) 2024 ZhengPeng

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""

# The attention blocks: where each sits in the graph, what its weights are named after, and the side
# of the features it sees.
BLOCKS = [("squeeze_module/squeeze_module.0", "squeeze_module.0", 32)] + [
    (f"decoder/decoder_block{i}", f"decoder.decoder_block{i}", side) for i, side in ((4, 32), (3, 64), (2, 128), (1, 256))
]
CONVS = ["aspp1", "aspp_deforms.0", "aspp_deforms.1", "aspp_deforms.2"]
SKIPS = ["/Concat_6_output_0", "/Concat_4_output_0", "/Concat_2_output_0"]

# How many steps the typical weight of an output is away from zero: more is finer and larger. Measured
# by storing one part coarsely at a time: the early layers of the backbone, which decide what is
# subject and what is not, need it fine, and the last ones and most of the decoder do not. The first
# line that fits counts.
FINENESS = [
    (r"/bb/layers\.[01]/|/bb/patch_embed", 32),
    (r"/bb/layers\.2/.*/attn/", 26),
    (r"/bb/layers\.2/.*/mlp/", 8),
    (r"/bb/layers\.2/downsample", 14),
    (r"/bb/layers\.3/.*/attn/", 9),
    (r"/bb/layers\.3/.*/mlp/", 6),
    (r"^/(squeeze_module|decoder/decoder_block4)", 13),
    (r"", 8),
]
# Weights smaller than this many numbers stay as they are.
SMALL = 2000


def fineness(name):
    """How finely the weight used by the node `name` is stored."""
    return next(f for where, f in FINENESS if re.search(where, name))


def without_deformable(model):
    """The graph with the deformable convolutions cut out: their results come in as inputs."""
    graph = model.graph
    maker = {o: n for n in graph.node for o in n.output}
    given = {f"/{b}/dec_att/{c}/bn/BatchNormalization_output_0": side for b, _, side in BLOCKS for c in CONVS}
    want = ["output_image"]
    for b, _, _ in BLOCKS:
        want.append(f"/{b}/relu_in/Relu_output_0")
        for c in CONVS:
            conv = f"/{b}/dec_att/{c}/atrous_conv"
            want += [f"{conv}/offset_conv/Conv_output_0", f"{conv}/Mul_output_0"]
    want += SKIPS
    needed, seen, todo = set(), set(given), list(want)
    while todo:
        value = todo.pop()
        if value in seen:
            continue
        seen.add(value)
        node = maker.get(value)
        if node is not None:
            needed.add(node.name)
            todo += [i for i in node.input if i]
    nodes = [n for n in graph.node if n.name in needed]
    used = {i for n in nodes for i in n.input}
    inputs = [i for i in graph.input if i.name == "input_image"]
    inputs += [helper.make_tensor_value_info(v, TensorProto.FLOAT, [1, None, s, s]) for v, s in given.items()]
    # What NeoSet reads between its own steps must stay, whatever an engine merges.
    outputs = list(graph.output) + [helper.make_tensor_value_info(v, TensorProto.FLOAT, None) for v in want[1:]]
    return nodes, [t for t in graph.initializer if t.name in used], inputs, outputs


def kernels(model):
    """The kernels of the deformable convolutions, one row per output, with their shifts."""
    weights = {t.name: t for t in model.graph.initializer}
    for _, own, _ in BLOCKS:
        for c in CONVS:
            at = f"{own}.dec_att.{c}"
            kernel = numpy_helper.to_array(weights[f"{at}.atrous_conv.regular_conv.weight"])
            gain, shift, mean, var = (
                numpy_helper.to_array(weights[f"{at}.bn.{v}"]) for v in ("weight", "bias", "running_mean", "running_var")
            )
            gain = gain / np.sqrt(var + np.float32(1e-5))
            yield f"{at}.weight", (kernel * gain[:, None, None, None]).astype(np.float32)
            yield f"{at}.shift", (shift - mean * gain).astype(np.float32)


def steps(rows, fine):
    """The step for each row of weights, rounded to ten bits so that every computer agrees on it."""
    rows = rows.astype(np.float64)
    step = np.sqrt((rows * rows).mean(axis=1)) / fine
    step = np.maximum(step, np.abs(rows).max(axis=1) / 127)
    step[step == 0] = 1
    mantissa, exponent = np.frexp(step)
    return np.ldexp(np.round(mantissa * 1024) / 1024, exponent).astype(np.float32)


def packed(name, weight, axis, fine):
    """`weight` as whole numbers and the node that multiplies them back into `name`."""
    rows = np.moveaxis(weight, axis, 0).reshape(weight.shape[axis], -1)
    step = steps(rows, fine)
    along = [1] * weight.ndim
    along[axis] = -1
    codes = np.clip(np.round(weight.astype(np.float64) / step.astype(np.float64).reshape(along)), -127, 127).astype(np.int8)
    node = helper.make_node("DequantizeLinear", [f"{name}.codes", f"{name}.steps"], [name], name=f"{name}.unpack", axis=axis)
    return node, [numpy_helper.from_array(codes, f"{name}.codes"), numpy_helper.from_array(step, f"{name}.steps")]


def make(model):
    nodes, weights, inputs, outputs = without_deformable(model)
    # The first step that computes with each value. The network looks at the picture at two sizes with
    # the same weights, which it passes on under a second name.
    user = {}
    for n in reversed(nodes):
        for place, i in enumerate(n.input):
            user[i] = user[n.output[0]] if n.op_type == "Identity" else (n.op_type, place, n.name)
    # What is used, the axis its outputs lie on, and the node that uses it.
    all_weights = []
    for t in weights:
        op, place, node = user[t.name]
        all_weights.append((t.name, numpy_helper.to_array(t), 1 if op == "MatMul" and place == 1 else 0, node))
    all_weights += [(name, w, 0, name) for name, w in kernels(model)]
    unpack, stored = [], []
    for name, w, axis, node in all_weights:
        if w.dtype == np.float32 and w.ndim >= 2 and w.size >= SMALL:
            n, tensors = packed(name, w, axis, fineness(node))
            stored += tensors
            # The kernels are not part of the graph: NeoSet multiplies those back itself.
            if name in user:
                unpack.append(n)
        else:
            stored.append(numpy_helper.from_array(w, name))
    graph = helper.make_graph(unpack + nodes, "subject", inputs, outputs, stored)
    made = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 17)], producer_name="NeoSet")
    made.ir_version = 8
    made.doc_string = ABOUT
    return made


def main():
    original, out = sys.argv[1:3]
    data = open(original, "rb").read()
    if hashlib.sha256(data).hexdigest() != ORIGINAL:
        sys.exit(f"{original} is not the file this was written for")
    plain = make(onnx.load_from_string(data)).SerializeToString(deterministic=True)
    # The numbers hardly repeat, so only their unequal frequencies are used.
    packer = zlib_ng.compressobj(9, zlib_ng.DEFLATED, 31, 9, zlib_ng.Z_HUFFMAN_ONLY)
    data = packer.compress(plain) + packer.flush()
    with open(out, "wb") as f:
        f.write(data)
    print(f"{out}: {len(data)} bytes, sha256 {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
