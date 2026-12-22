//! Running the precise model.
//!
//! The model is *BiRefNet* (general use, Swin-T backbone) by Peng Zheng and others, MIT licence, in
//! the ONNX file its author publishes. It runs on [`rten`], a runtime written in Rust, so nothing
//! has to be installed next to NeoSet.
//!
//! The file spells each of its twenty deformable convolutions out as some seventy basic operations
//! that gather every sample of every kernel position at once. Run as written, that takes over 7 GB
//! of memory. So the network is run in six parts, and the deformable convolutions between them
//! ([`deform_conv`]) are computed here, a strip of rows at a time: the same numbers in a fraction
//! of the memory.

use std::path::Path;

use rayon::prelude::*;
use rten::{Model, ModelOptions, NodeId, Value, ValueOrView};
use rten_gemm::{BiasVector, GemmExecutor, GemmInputA, GemmInputB, GemmOptions};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

/// The side of the square the network sees.
pub const SIDE: usize = 1024;

/// The network's five attention blocks in the order they run: where each sits, and what its weights
/// are named after.
const BLOCKS: [(&str, &str); 5] = [
    ("squeeze_module/squeeze_module.0", "squeeze_module.0"),
    ("decoder/decoder_block4", "decoder.decoder_block4"),
    ("decoder/decoder_block3", "decoder.decoder_block3"),
    ("decoder/decoder_block2", "decoder.decoder_block2"),
    ("decoder/decoder_block1", "decoder.decoder_block1"),
];
/// The deformable convolutions of a block, with their kernel sizes.
const CONVS: [(&str, usize); 4] = [("aspp1", 1), ("aspp_deforms.0", 1), ("aspp_deforms.1", 3), ("aspp_deforms.2", 7)];
/// What the first part computes that the decoder needs again later.
const SKIPS: [&str; 3] = ["/Concat_6_output_0", "/Concat_4_output_0", "/Concat_2_output_0"];

/// One deformable convolution of the network.
#[derive(Debug)]
struct Deform {
    kernel: usize,
    offsets: NodeId,
    strengths: NodeId,
    output: NodeId,
    /// `[outputs, inputs, kernel, kernel]`.
    weight: NdTensor<f32, 4>,
    bias: Vec<f32>,
}

#[derive(Debug)]
struct Block {
    features: NodeId,
    convs: Vec<Deform>,
}

/// The loaded network.
pub struct Network {
    model: Model,
    input: NodeId,
    output: NodeId,
    skips: Vec<NodeId>,
    blocks: Vec<Block>,
}

impl std::fmt::Debug for Network {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Network").field("blocks", &self.blocks.len()).finish_non_exhaustive()
    }
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

impl Network {
    /// Loads the model file.
    pub fn load(path: &Path) -> Result<Self, Failure> {
        let model = ModelOptions::with_all_ops().load_file(path)?;
        let id = |name: &str| model.node_id(name);
        let input = id("input_image")?;
        let output = id("output_image")?;
        let skips = SKIPS.iter().map(|n| id(n)).collect::<Result<Vec<_>, _>>()?;
        let mut blocks = Vec::new();
        for (b, weights) in BLOCKS {
            let mut convs = Vec::new();
            for (name, kernel) in CONVS {
                let at = format!("/{b}/dec_att/{name}/atrous_conv");
                let own = format!("{weights}.dec_att.{name}");
                let [w] = model.run_n(Vec::new(), [id(&format!("{own}.atrous_conv.regular_conv.weight"))?], None)?;
                let mut weight: NdTensor<f32, 4> = w.try_into()?;
                // The normalisation that follows is a scale and a shift per output: folded in.
                let vector = |what: &str| -> Result<Vec<f32>, Failure> {
                    let [v] = model.run_n(Vec::new(), [id(&format!("{own}.bn.{what}"))?], None)?;
                    let v: NdTensor<f32, 1> = v.try_into()?;
                    Ok(v.into_data())
                };
                let (gain, mut bias, mean, var) = (vector("weight")?, vector("bias")?, vector("running_mean")?, vector("running_var")?);
                let per = weight.len() / gain.len().max(1);
                let data = weight.data_mut().ok_or("weights are not contiguous")?;
                for (((w, b), g), (m, v)) in data.chunks_mut(per).zip(&mut bias).zip(&gain).zip(mean.iter().zip(&var)) {
                    let g = g / (v + 1e-5).sqrt();
                    w.iter_mut().for_each(|w| *w *= g);
                    *b -= m * g;
                }
                convs.push(Deform {
                    kernel,
                    offsets: id(&format!("{at}/offset_conv/Conv_output_0"))?,
                    strengths: id(&format!("{at}/Mul_output_0"))?,
                    output: id(&format!("/{b}/dec_att/{name}/bn/BatchNormalization_output_0"))?,
                    weight,
                    bias,
                });
            }
            blocks.push(Block { features: id(&format!("/{b}/relu_in/Relu_output_0"))?, convs });
        }
        Ok(Self { model, input, output, skips, blocks })
    }

    /// Runs the network on a prepared `[1, 3, SIDE, SIDE]` picture. Returns the `SIDE × SIDE`
    /// scores (before the sigmoid). `step` is called with the share done and stops the run when it
    /// returns `false` (then the result is `None`).
    pub fn run(&self, picture: NdTensor<f32, 4>, step: &dyn Fn(f32) -> bool) -> Result<Option<Vec<f32>>, Failure> {
        // Values the next part still needs, by node.
        let mut held: Vec<(NodeId, Value)> = vec![(self.input, picture.into())];
        for (i, block) in self.blocks.iter().enumerate() {
            if !step(i as f32 / (self.blocks.len() + 1) as f32) {
                return Ok(None);
            }
            let mut want: Vec<NodeId> = vec![block.features];
            want.extend(block.convs.iter().flat_map(|c| [c.offsets, c.strengths]));
            if i == 0 {
                want.extend(&self.skips);
            }
            let inputs: Vec<(NodeId, ValueOrView)> = held.iter().map(|(id, v)| (*id, ValueOrView::from(v))).collect();
            let mut got = self.model.run(inputs, &want, None)?.into_iter();
            let features: Value = got.next().ok_or("no features")?;
            let mut made = Vec::new();
            {
                let x: NdTensorView<f32, 4> = (&features).try_into()?;
                for c in &block.convs {
                    let offsets: NdTensor<f32, 4> = got.next().ok_or("no offsets")?.try_into()?;
                    let strengths: NdTensor<f32, 4> = got.next().ok_or("no strengths")?.try_into()?;
                    made.push((c.output, Value::from(deform_conv(&x, &offsets, &strengths, c)?)));
                }
            }
            if i == 0 {
                held.extend(self.skips.iter().copied().zip(got));
            } else {
                // The decoder still needs the skipped-ahead features and the picture (it adds
                // patches of it at every size); the finished block's values are done with.
                held.retain(|(id, _)| *id == self.input || self.skips.contains(id));
            }
            held.push((block.features, features));
            held.append(&mut made);
        }
        if !step(self.blocks.len() as f32 / (self.blocks.len() + 1) as f32) {
            return Ok(None);
        }
        let inputs: Vec<(NodeId, ValueOrView)> = held.iter().map(|(id, v)| (*id, ValueOrView::from(v))).collect();
        let [out] = self.model.run_n(inputs, [self.output], None)?;
        let out: NdTensor<f32, 4> = out.try_into()?;
        Ok(Some(out.into_data()))
    }
}

/// A modulated deformable convolution (stride 1, padding to keep the size): each kernel position
/// reads the features at its own place plus an offset learned per pixel, scaled by a learned
/// strength. Samples outside the features are zero.
///
/// `offsets` holds `[1, 2·k², h, w]` (down, across for each kernel position) and `strengths`
/// `[1, k², h, w]`.
fn deform_conv(
    x: &NdTensorView<f32, 4>,
    offsets: &NdTensor<f32, 4>,
    strengths: &NdTensor<f32, 4>,
    c: &Deform,
) -> Result<NdTensor<f32, 4>, Failure> {
    let [_, channels, h, w] = x.shape();
    let [outputs, ..] = c.weight.shape();
    let k2 = c.kernel * c.kernel;
    // The features with a border of zeros, so a sample beyond the edge reads zero.
    let (pw, ph) = (w + 2, h + 2);
    let mut padded = vec![0.0f32; channels * pw * ph];
    let features = x.to_contiguous();
    let features = features.data();
    padded.par_chunks_mut(pw * ph).zip(features.par_chunks(w * h)).for_each(|(p, f)| {
        for (y, row) in f.chunks(w).enumerate() {
            p[(y + 1) * pw + 1..(y + 1) * pw + 1 + w].copy_from_slice(row);
        }
    });
    let off = offsets.data().ok_or("offsets are not contiguous")?;
    let strength = strengths.data().ok_or("strengths are not contiguous")?;
    let gemm = GemmExecutor::<f32>::new();
    let kernel = c.weight.reshaped([outputs, channels * k2]);
    let kernel = gemm.prepack_a(kernel.view());
    let half = (c.kernel / 2) as f32;
    // Strips of rows: enough pixels for the matrix product to be efficient, few enough to stay small.
    let rows = (2048 / w).clamp(1, h);
    let strips: Vec<Result<Vec<f32>, String>> = (0..h.div_ceil(rows))
        .into_par_iter()
        .map(|s| {
            let y0 = s * rows;
            let n = rows.min(h - y0) * w;
            let mut samples = vec![0.0f32; channels * k2 * n];
            let mut at = vec![0u32; n];
            let mut weights = vec![[0.0f32; 4]; n];
            for k in 0..k2 {
                let (ky, kx) = ((k / c.kernel) as f32 - half, (k % c.kernel) as f32 - half);
                for i in 0..n {
                    let p = y0 * w + i;
                    // `+ 1` for the border; clamped so that everything outside lands on it.
                    let sy = (p / w) as f32 + ky + off[2 * k * w * h + p] + 1.0;
                    let sx = (p % w) as f32 + kx + off[(2 * k + 1) * w * h + p] + 1.0;
                    let (fy, fx) = (sy.floor(), sx.floor());
                    let inside = fy >= 0.0 && fx >= 0.0 && fy < (ph - 1) as f32 && fx < (pw - 1) as f32;
                    if !inside {
                        weights[i] = [0.0; 4];
                        at[i] = 0;
                        continue;
                    }
                    let (ty, tx) = (sy - fy, sx - fx);
                    let m = strength[k * w * h + p];
                    at[i] = (fy as usize * pw + fx as usize) as u32;
                    weights[i] = [m * (1.0 - ty) * (1.0 - tx), m * (1.0 - ty) * tx, m * ty * (1.0 - tx), m * ty * tx];
                }
                for ch in 0..channels {
                    let f = &padded[ch * pw * ph..(ch + 1) * pw * ph];
                    let out = &mut samples[(ch * k2 + k) * n..(ch * k2 + k + 1) * n];
                    for ((o, a), t) in out.iter_mut().zip(&at).zip(&weights) {
                        let a = *a as usize;
                        *o = f[a] * t[0] + f[a + 1] * t[1] + f[a + pw] * t[2] + f[a + pw + 1] * t[3];
                    }
                }
            }
            let samples = NdTensorView::from_data([channels * k2, n], samples.as_slice());
            let mut out = vec![0.0f32; outputs * n];
            let options = GemmOptions { bias: Some(BiasVector::Column(&c.bias)), ..GemmOptions::default() };
            gemm.gemm(&mut out, GemmInputA::Packed(&kernel), GemmInputB::Unpacked(samples), options).map_err(|e| format!("{e:?}"))?;
            Ok(out)
        })
        .collect();
    let mut out = NdTensor::<f32, 4>::zeros([1, outputs, h, w]);
    let data = out.data_mut().ok_or("output is not contiguous")?;
    for (s, strip) in strips.into_iter().enumerate() {
        let strip = strip?;
        let n = strip.len() / outputs;
        for (o, row) in strip.chunks(n).enumerate() {
            let at = o * w * h + s * rows * w;
            data[at..at + n].copy_from_slice(row);
        }
    }
    Ok(out)
}
