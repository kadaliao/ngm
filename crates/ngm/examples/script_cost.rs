//! How long the composition's own code takes per frame (QuickJS, one
//! thread), and for React compositions, the layout after it.
use ngm::dom::{self, Assets};
use ngm::script::{Frame, Instance, Script};
use ngm::text::Text;
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: script_cost <entry> [composition-id]");
    let id = args.next();
    let script = Script::load(path.as_ref()).unwrap();
    let t0 = Instant::now();
    let instance = Instance::new(&script).unwrap();
    let meta = instance.meta(id.as_deref(), None).unwrap();
    let setup = t0.elapsed();
    let assets = Assets::new(script.public.clone());
    let styles = script.styles(&instance.stylesheets, (meta.width as f32, meta.height as f32)).unwrap();
    let mut text = Text::default();
    let (mut js, mut layout) = (Duration::ZERO, Duration::ZERO);
    let mut nodes = 0;
    for i in 0..meta.frames {
        let t0 = Instant::now();
        let frame = instance.frame(i).unwrap();
        js += t0.elapsed();
        let t0 = Instant::now();
        nodes += match frame {
            Frame::Nodes(n) => n.len(),
            Frame::Dom(d) => dom::lower(&d, &mut text, &assets, &styles, meta.width as f32, meta.height as f32).unwrap().len(),
        };
        layout += t0.elapsed();
    }
    let per = |d: Duration| d.as_secs_f64() * 1e3 / meta.frames as f64;
    println!(
        "setup {:.1} ms; per frame {:.3} ms script, {:.3} ms layout, over {} frames ({} top-level nodes)",
        setup.as_secs_f64() * 1e3,
        per(js),
        per(layout),
        meta.frames,
        nodes
    );
}
