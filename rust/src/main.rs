//! cdr2x4 CLI:
//!   cdr2x4 <src.cdr> [out.X4.cdr]          # 降级重建 X4
//!   cdr2x4 --svg <src.cdr> [out.svg]        # 只导出曲线路径 SVG
//!   可加 --progress：向 stderr 打印阶段+千分比进度（调试/校准用）
use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

static P_STAGE: AtomicU32 = AtomicU32::new(0);
static P_PM: AtomicU32 = AtomicU32::new(u32::MAX);
static P_T0: OnceLock<Instant> = OnceLock::new();

fn print_progress(stage: u32, pm: u32) {
    let prev_pm = P_PM.swap(pm, Ordering::Relaxed);
    let prev_st = P_STAGE.swap(stage, Ordering::Relaxed);
    let bucket = |p: u32| p / 20; // 每 2% 打一行
    if stage != prev_st || bucket(pm) != bucket(prev_pm) || pm == 1000 {
        let t = P_T0.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!("  [{:>3}%] stage {}  +{:.2}s", pm / 10, stage, t);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut svg_mode = false;
    let mut show_progress = false;
    let mut rest: Vec<String> = Vec::new();
    for a in args.iter().skip(1) {
        if a == "--svg" {
            svg_mode = true;
        } else if a == "--progress" {
            show_progress = true;
        } else {
            rest.push(a.clone());
        }
    }
    if rest.is_empty() || rest[0] == "-h" || rest[0] == "--help" {
        eprintln!("用法: cdr2x4 <源.cdr> [输出.cdr]");
        eprintln!("      cdr2x4 --svg <源.cdr> [输出.svg]");
        eprintln!("      可加 --progress 打印阶段进度");
        std::process::exit(if rest.is_empty() { 2 } else { 0 });
    }
    P_T0.get_or_init(Instant::now);
    if show_progress {
        cdr2x4::progress::set_native_hook(Some(print_progress));
    }
    let src_path = &rest[0];
    let t0 = std::time::Instant::now();
    let src = match std::fs::read(src_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("读取失败 {}: {}", src_path, e);
            std::process::exit(1);
        }
    };
    if svg_mode {
        let out_path = if rest.len() > 1 {
            rest[1].clone()
        } else {
            let s = src_path.rsplit_once('.').map(|(a, _)| a).unwrap_or(src_path);
            format!("{}.svg", s)
        };
        match cdr2x4::convert_to_svg(&src) {
            Ok(text) => {
                let mut f = std::fs::File::create(&out_path).expect("创建输出文件失败");
                f.write_all(text.as_bytes()).expect("写入失败");
                println!(
                    "written {} ({} B, {} paths, {:.1}s)",
                    out_path,
                    text.len(),
                    text.matches("<path").count(),
                    t0.elapsed().as_secs_f64()
                );
            }
            Err(e) => {
                eprintln!("SVG 导出失败: {}", e);
                std::process::exit(1);
            }
        }
        return;
    }
    let out_path = if rest.len() > 1 {
        rest[1].clone()
    } else {
        let s = src_path.rsplit_once('.').map(|(a, _)| a).unwrap_or(src_path);
        format!("{}.rebuilt.X4.cdr", s)
    };
    match cdr2x4::convert_cdr(&src) {
        Ok(out) => {
            let mut f = std::fs::File::create(&out_path).expect("创建输出文件失败");
            f.write_all(&out).expect("写入失败");
            println!("written {} ({} B, {:.1}s)", out_path, out.len(), t0.elapsed().as_secs_f64());
        }
        Err(e) => {
            eprintln!("转换失败: {}", e);
            std::process::exit(1);
        }
    }
}