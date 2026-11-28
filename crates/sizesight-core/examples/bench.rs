//! `cargo run --release -p sizesight-core --example bench -- C:\`
use sizesight_core::{format_count, format_size, scan};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "C:\\".into());
    let st = scan::start(&path, scan::ScanOptions::default());
    while !st.is_done() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let t = st.tree.read();
    println!(
        "{path}: {} em {} arquivos, {} nós, engine={:?}, {:.2?}, memória ~{}",
        format_size(t.root().size),
        format_count(t.root().files as u64),
        format_count(t.len() as u64),
        *st.engine.lock(),
        st.elapsed(),
        format_size(t.memory_bytes() as u64)
    );
    if let Some(e) = st.error.lock().as_ref() {
        println!("aviso: {e}");
    }
    let t0 = std::time::Instant::now();
    let r = sizesight_core::layout::layout(
        &t,
        0,
        sizesight_core::layout::Rect::new(0.0, 0.0, 1600.0, 1000.0),
        &Default::default(),
    );
    println!("layout: {} retângulos em {:.2?}", r.len(), t0.elapsed());
    let t0 = std::time::Instant::now();
    let c = sizesight_core::analysis::cleanup_candidates(&t, 0);
    let s = sizesight_core::analysis::analyze(&t, 0, 100);
    println!("análise: {} candidatos, {} extensões em {:.2?}", c.len(), s.by_ext.len(), t0.elapsed());
}
