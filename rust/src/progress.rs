//! 转换进度上报（wasm 下通过 import `env.cdr_progress(stage, permille)` 回调 JS）。
//!
//! 约定：stage 为阶段编号（1..=7，见 lib.rs 的 STAGE 常量说明），permille 为**整次调用**的
//! 总进度千分比 0..=1000。相邻重复或回退的同一 (stage, permille) 只上报一次。
//! 原生构建（exe/dll）为空操作（CLI 中可用 `--progress` 打印，见 main.rs）。
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
extern "C" {
    fn cdr_progress(stage: u32, permille: u32);
}

static LAST: AtomicU64 = AtomicU64::new(u64::MAX);

/// 可选的原生侧监听（CLI `--progress` 用；wasm 下不会用到）。
static NATIVE_HOOK: AtomicU64 = AtomicU64::new(0);

pub fn set_native_hook(f: Option<fn(u32, u32)>) {
    // 仅原生构建有意义：把函数指针塞进 u64
    let v = match f {
        Some(p) => p as usize as u64,
        None => 0,
    };
    NATIVE_HOOK.store(v, Ordering::Relaxed);
}

/// 上报进度：stage 1..=7，permille 0..=1000。
pub fn report(stage: u32, permille: u32) {
    let p = permille.min(1000);
    let key = ((stage as u64) << 32) | p as u64;
    if LAST.swap(key, Ordering::Relaxed) == key {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    unsafe {
        cdr_progress(stage, p);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let h = NATIVE_HOOK.load(Ordering::Relaxed);
        if h != 0 {
            let f: fn(u32, u32) = unsafe { std::mem::transmute(h as usize) };
            f(stage, p);
        }
    }
}

/// 一个阶段的进度区间：[lo, hi] 千分比（属于总体 0..=1000）。
#[derive(Clone, Copy)]
pub struct Phase {
    pub stage: u32,
    pub lo: u32,
    pub hi: u32,
}

impl Phase {
    pub fn new(stage: u32, lo: u32, hi: u32) -> Self {
        Phase { stage, lo, hi }
    }
    /// 按 done/total 映射到 [lo, hi]；total==0 视为完成。
    pub fn at(&self, done: usize, total: usize) {
        let f = if total == 0 {
            1.0
        } else {
            (done.min(total) as f64) / (total as f64)
        };
        let span = self.hi.saturating_sub(self.lo) as f64;
        let v = self.lo + (span * f) as u32;
        report(self.stage, v);
    }
    /// 该阶段结束。
    pub fn done(&self) {
        report(self.stage, self.hi);
    }
}

/// 阶段编号（JS 侧同表，改动需两端同步）
pub const ST_READ_ZIP: u32 = 1; // 读取 / 解压输入 zip
pub const ST_TREE: u32 = 2; // 解析结构 / 建目标树 / 字体表
pub const ST_RESOLVE: u32 = 3; // 转换对象数据（resolve + loda/txsm/trfd）
pub const ST_WRITE_DOC: u32 = 4; // 生成 X4 文档流 + 大小表
pub const ST_PACK: u32 = 5; // 压缩打包（riffData：bmpt/aux/doc/table）
pub const ST_WRITE_ZIP: u32 = 6; // 写输出 zip
pub const ST_SVG: u32 = 7; // 导出 SVG（遍历文档流 → 路径文本）