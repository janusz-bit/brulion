//! Brulion's parser on the benchmark page, from Rust: block kinds, and the time per parse.
fn main() {
    let path = std::env::args().nth(1).expect("a page");
    let content = std::fs::read_to_string(&path).unwrap();
    let t = std::time::Instant::now();
    let runs = 200;
    let mut blocks = Vec::new();
    for _ in 0..runs {
        blocks = brulion_core_ffi::parse_note("Strona.md", &content);
    }
    let per = t.elapsed().as_secs_f64() * 1e3 / runs as f64;
    let tasks = blocks.iter().filter(|b| b.task >= 0).count();
    let headings = blocks.iter().filter(|b| b.kind == 2).count();
    let nested = blocks.iter().filter(|b| b.depth > 0).count();
    println!("{} blocks ({headings} headings, {tasks} tasks, {nested} nested); parseNote through cxx: {per:.3} ms a page", blocks.len());
    println!("block 4: {:?}", blocks[4]);
}
