//! How long the composition's own code takes per frame (QuickJS, one thread).
use ngm::script::{Instance, Script};
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("usage: script_cost <composition.ts>");
    let script = Script::load(path.as_ref()).unwrap();
    let t0 = Instant::now();
    let instance = Instance::new(&script).unwrap();
    let meta = instance.meta().unwrap();
    let setup = t0.elapsed();
    let t0 = Instant::now();
    let mut nodes = 0;
    for i in 0..meta.frames {
        nodes += instance.frame(i).unwrap().len();
    }
    let per = t0.elapsed().as_secs_f64() * 1e3 / meta.frames as f64;
    println!("setup {:.1} ms; {:.3} ms per frame over {} frames ({} top-level nodes)", setup.as_secs_f64() * 1e3, per, meta.frames, nodes);
}
