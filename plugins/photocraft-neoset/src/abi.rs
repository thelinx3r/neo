//! The module's exports (PhotoCraft plug-in ABI v1, `docs/plugins.md` upstream).
//!
//! Rust counts an unmangled export as unsafe code, which is why this one module allows it. Nothing
//! here dereferences a pointer: `pc_alloc` hands the host the address of an ordinary `Vec<u8>`
//! that it keeps in a registry, and `pc_filter` finds that vector again by its address and reads
//! and writes it as a slice. An address the module did not hand out is an error, never a read.
//!
//! Every band runs in a fresh instance, so the registry only ever holds the two blocks of one call
//! (pixels and parameters) and nothing is freed.
#![allow(unsafe_code)]

use std::sync::{Mutex, OnceLock};

use crate::{ABI_VERSION, Error, Look};

/// Blocks handed out by `pc_alloc`.
static BLOCKS: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
/// The manifest text (its address must stay valid while the host reads it).
static MANIFEST: OnceLock<String> = OnceLock::new();

/// The ABI this module implements.
#[unsafe(no_mangle)]
pub extern "C" fn pc_abi_version() -> i32 {
    ABI_VERSION
}

/// `len << 32 | ptr` of the manifest JSON (0 when the payload is unreadable, which the host
/// reports as a bad manifest). The manifest is precomputed in the payload block, so this costs
/// next to nothing; a block without one has it built from the payload once.
#[unsafe(no_mangle)]
pub extern "C" fn pc_manifest() -> i64 {
    let stored = crate::embedded().map(|s| s.manifest).filter(|m| !m.is_empty());
    let text: &[u8] = match stored {
        Some(m) => m,
        None => MANIFEST.get_or_init(|| Look::embedded().map(|l| l.manifest().to_string()).unwrap_or_default()).as_bytes(),
    };
    if text.is_empty() {
        return 0;
    }
    let (len, at) = (text.len() as u64, address(text.as_ptr()) as u64);
    ((len << 32) | at) as i64
}

/// A zeroed block of `size` bytes the host may write, or 0 when memory runs out.
#[unsafe(no_mangle)]
pub extern "C" fn pc_alloc(size: i32) -> i32 {
    let Ok(size) = usize::try_from(size) else { return 0 };
    let size = size.max(1);
    let mut block = Vec::new();
    if block.try_reserve_exact(size).is_err() {
        return 0;
    }
    block.resize(size, 0u8);
    let at = address(block.as_ptr());
    let Ok(mut blocks) = BLOCKS.lock() else { return 0 };
    if blocks.try_reserve(1).is_err() {
        return 0;
    }
    // Moving the vector into the registry keeps its buffer (and so the address) where it is.
    blocks.push(block);
    at as i32
}

/// Filters the band at `buf` in place; 0 on success, otherwise [`Error::code`].
#[unsafe(no_mangle)]
pub extern "C" fn pc_filter(
    buf: i32,
    buf_len: i32,
    width: i32,
    height: i32,
    channels: i32,
    format: i32,
    params: i32,
    params_len: i32,
) -> i32 {
    let dims = (usize::try_from(width), usize::try_from(height), usize::try_from(channels));
    let (Ok(width), Ok(height), Ok(channels)) = dims else {
        return Error::Buffer("negative size".into()).code();
    };
    match filter(Block { at: buf, len: buf_len }, width, height, channels, format as u32, Block { at: params, len: params_len }) {
        Ok(()) => 0,
        Err(e) => e.code(),
    }
}

/// An address and a length as the host passes them.
#[derive(Clone, Copy, Debug)]
struct Block {
    at: i32,
    len: i32,
}

fn address(p: *const u8) -> u32 {
    // Linear memory is at most 4 GiB, so every address fits; the host reads it back as unsigned.
    u32::try_from(p as usize).unwrap_or(0)
}

/// The registry entry holding `b` (the host may use less than it asked for, never more).
fn find(blocks: &[Vec<u8>], b: Block) -> Option<usize> {
    let len = usize::try_from(b.len).ok()?;
    blocks.iter().position(|v| address(v.as_ptr()) == b.at as u32 && v.len() >= len)
}

fn filter(buf: Block, width: usize, height: usize, channels: usize, format: u32, params: Block) -> Result<(), Error> {
    let look = Look::embedded()?;
    let mut blocks = BLOCKS.lock().map_err(|_| Error::Buffer("registry unavailable".into()))?;
    let pi = find(&blocks, params).ok_or_else(|| Error::Params("not a block from pc_alloc".into()))?;
    let bi = find(&blocks, buf).ok_or_else(|| Error::Buffer("not a block from pc_alloc".into()))?;
    let plen = usize::try_from(params.len).unwrap_or(0);
    let blen = usize::try_from(buf.len).unwrap_or(0);
    let text = blocks[pi][..plen].to_vec();
    let bytes = &mut blocks[bi][..blen];
    let mut samples: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    look.run(&mut samples, width, height, channels, format, &text)?;
    for (c, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(&samples) {
        *c = v.to_le_bytes();
    }
    Ok(())
}
