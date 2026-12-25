//! wasm 网页入口：手写 C ABI（不需要 wasm-bindgen 工具链）。
//!
//! JS 侧用法（见 web/cdr2x4.js）：
//!   const ptr = exports.cdr_alloc(len);  // 得到输入缓冲区（wasm 内存线性区），写入源文件字节
//!   const out = exports.cdr_convert(ptr, len);   // 返回结果缓冲区
//!   // out 的前 8 字节: [status u32][payload_len u32]，随后是 payload（status=0: X4 文件字节; 1: 错误信息 utf8）
//!   exports.cdr_free(ptr, len); exports.cdr_free(out, 8 + payload_len);
use std::mem;
use std::slice;

/// 分配 len 字节输入缓冲区（清零）；用 cdr_free(ptr, len) 释放。
#[no_mangle]
pub extern "C" fn cdr_alloc(len: usize) -> *mut u8 {
    let v: Vec<u8> = vec![0u8; len];
    let mut bx: Box<[u8]> = v.into_boxed_slice();
    let p = bx.as_mut_ptr();
    mem::forget(bx);
    p
}

/// 释放 cdr_alloc / cdr_convert 返回的缓冲区（len 必须是当初分配时的字节数）。
#[no_mangle]
pub extern "C" fn cdr_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    unsafe {
        let s = slice::from_raw_parts_mut(ptr, len);
        let _ = Box::from_raw(s as *mut [u8]);
    }
}

/// 转换入口。返回 [status u32][payload_len u32][payload...] 的缓冲区地址；
/// status: 0 = 成功（payload 为 X4 .cdr 文件字节），1 = 失败（payload 为 UTF-8 错误信息）。
/// 返回的缓冲区总长 8 + payload_len，用 cdr_free(ptr, 8 + payload_len) 释放。
#[no_mangle]
pub extern "C" fn cdr_convert(src_ptr: *const u8, src_len: usize) -> *mut u8 {
    let src = if src_len == 0 || src_ptr.is_null() {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(src_ptr, src_len) }
    };
    let (status, payload): (u32, Vec<u8>) = match crate::convert_cdr(src) {
        Ok(v) => (0, v),
        Err(e) => (1, e.into_bytes()),
    };
    let mut out: Vec<u8> = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&status.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    let mut bx: Box<[u8]> = out.into_boxed_slice();
    let p = bx.as_mut_ptr();
    mem::forget(bx);
    p
}

/// SVG 导出入口（只含曲线/路径对象的纯 <path> SVG）。
/// 返回约定同 cdr_convert：[status u32][payload_len u32][payload]；
/// status=0: payload 为 UTF-8 SVG 文本；1: 错误信息。
#[no_mangle]
pub extern "C" fn cdr_svg(src_ptr: *const u8, src_len: usize) -> *mut u8 {
    let src = if src_len == 0 || src_ptr.is_null() {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(src_ptr, src_len) }
    };
    let (status, payload): (u32, Vec<u8>) = match crate::convert_to_svg(src) {
        Ok(s) => (0, s.into_bytes()),
        Err(e) => (1, e.into_bytes()),
    };
    let mut out: Vec<u8> = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&status.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    let mut bx: Box<[u8]> = out.into_boxed_slice();
    let p = bx.as_mut_ptr();
    mem::forget(bx);
    p
}