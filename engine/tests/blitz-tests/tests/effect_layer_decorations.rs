use anyrender::recording::RenderCommand;
use anyrender::{Scene, render_to_buffer};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::DocumentConfig;
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_paint::paint_scene;
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

const CANVAS: u32 = 120;

fn doc(html: &str, scale: f32) -> HtmlDocument {
    let s = (CANVAS as f32 * scale).round() as u32;
    let mut d = HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(s, s, scale, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    d.resolve_at_time_origin();
    d
}

fn sample(html: &str, scale: f32, x: f32, y: f32) -> [u8; 3] {
    let s = (CANVAS as f32 * scale).round() as u32;
    let mut d = doc(html, scale);
    let b = render_to_buffer::<VelloCpuImageRenderer, _>(
        |sc| paint_scene(sc, &mut d, 1.0, s, s, 0, 0),
        s,
        s,
    );
    let i = ((y * scale).round() as usize * s as usize + (x * scale).round() as usize) * 4;
    [b[i], b[i + 1], b[i + 2]]
}

fn sample_box(style: &str, scale: f32, x: f32, y: f32) -> [u8; 3] {
    sample(
        &format!(
            "<html><body style='margin:0;background:#fff'><div style='margin:30px;width:60px;height:60px;{style}'></div></body></html>"
        ),
        scale,
        x,
        y,
    )
}

fn scene(html: &str) -> Scene {
    let mut sc = Scene::new();
    paint_scene(&mut sc, &mut doc(html, 1.0), 1.0, CANVAS, CANVAS, 0, 0);
    sc
}

#[test]
fn opacity_fades_outset_box_shadow_and_outline() {
    for s in [0.5, 1.0, 2.0] {
        let o1 = sample_box("opacity:1.0;outline:10px solid #f00", s, 25.0, 60.0);
        let oh = sample_box("opacity:0.5;outline:10px solid #f00", s, 25.0, 60.0);
        assert!(o1[0] >= 253 && o1[1] <= 2 && oh[0] >= 253 && (oh[1] as i32 - 128).abs() <= 2);

        let s1 = sample_box("opacity:1.0;box-shadow:0 0 0 10px #00f", s, 25.0, 60.0);
        let sh = sample_box("opacity:0.5;box-shadow:0 0 0 10px #00f", s, 25.0, 60.0);
        assert!(s1[2] >= 253 && s1[0] <= 2 && sh[2] >= 253 && (sh[0] as i32 - 128).abs() <= 2);

        let blur = |op| {
            255.0
                - sample_box(
                    &format!("opacity:{op};box-shadow:0 0 8px #00f"),
                    s,
                    28.0,
                    60.0,
                )[0] as f32
        };
        assert!((blur("0.5") - blur("1.0") * 0.5).abs() <= 3.0 && blur("1.0") > 20.0);

        let t = sample_box(
            "background:transparent;opacity:0.5;box-shadow:0 0 0 12px #00f",
            s,
            60.0,
            60.0,
        );
        assert_eq!(t, [255, 255, 255]);
    }
}

#[test]
fn group_compositing_and_overflow_clip_preserve_paint_order() {
    for s in [0.5, 1.0, 2.0] {
        let g = sample_box(
            "opacity:0.5;box-shadow:0 0 0 12px #f00,0 0 0 12px #00f",
            s,
            22.0,
            60.0,
        );
        assert!(g[0] >= 254 && (g[1] as i32 - 128).abs() <= 1 && (g[2] as i32 - 128).abs() <= 1);

        let html = "<html><body style='margin:0;background:#fff'>\
            <div style='margin:30px;width:60px;height:60px;overflow:hidden;opacity:0.5;outline:6px solid #0f0;box-shadow:0 0 0 12px #00f;background:#fff'>\
                <div style='width:200px;height:200px;background:#ff0'></div></div></body></html>";
        let (outline, shadow, outside) = (
            sample(html, s, 27.0, 60.0),
            sample(html, s, 21.0, 60.0),
            sample(html, s, 10.0, 60.0),
        );
        assert!(outline[1] >= 253 && (outline[0] as i32 - 128).abs() <= 2);
        assert!(shadow[2] >= 253 && (shadow[0] as i32 - 128).abs() <= 2);
        assert_eq!(outside, [255, 255, 255]);
    }
}

#[test]
fn filter_and_backdrop_filter_layer_bounds() {
    let f_scene = scene(
        "<html><body style='margin:0;background:#000'><div style='margin:30px;width:60px;height:60px;filter:invert(1);outline:6px solid #f00;box-shadow:0 0 0 12px #f00'></div></body></html>",
    );
    let (idx, f_layer) = f_scene
        .commands
        .iter()
        .enumerate()
        .find_map(|(i, c)| match c {
            RenderCommand::PushLayer(l) if l.filter.is_some() => Some((i, l)),
            _ => None,
        })
        .expect("filter layer");
    // A layer that doesn't clip its overflow reaches the edges of the viewport
    assert_eq!(f_layer.clip.to_svg(), "M-30,-30 L90,-30 L90,90 L-30,90 Z");

    let pop_idx = f_scene.commands[idx..]
        .iter()
        .position(|c| matches!(c, RenderCommand::PopLayer))
        .map(|i| idx + i)
        .unwrap();
    let inner = &f_scene.commands[idx + 1..pop_idx];
    assert!(
        inner
            .iter()
            .any(|c| matches!(c, RenderCommand::BoxShadow(_)))
    );
    assert!(
        inner
            .iter()
            .any(|c| matches!(c, RenderCommand::Fill(_) | RenderCommand::Stroke(_)))
    );

    let bd_scene = scene(
        "<html><body style='margin:0;background:#fff'><div style='margin:20px;width:60px;height:60px;backdrop-filter:blur(4px);opacity:0.5;box-shadow:0 0 0 12px rgb(0,0,255)'></div></body></html>",
    );
    let layers: Vec<_> = bd_scene
        .commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::PushLayer(l) => Some(l),
            _ => None,
        })
        .collect();
    let bd = layers.iter().find(|l| l.filter.is_some()).unwrap();
    let op = layers
        .iter()
        .find(|l| l.filter.is_none() && (l.alpha - 0.5).abs() < 1e-4)
        .unwrap();
    assert_eq!(bd.alpha, 0.5);
    // The backdrop next to the element is blurred into it
    let bounds = bd.clip.control_box();
    assert!(bounds.x0 < -2.0 && bounds.y1 > 62.0, "{bounds:?}");
    // The shadow reaches 12 pixels out of the box
    assert_eq!(
        op.clip.to_svg(),
        "M-14.5,-14.5 L74.5,-14.5 L74.5,74.5 L-14.5,74.5 Z"
    );
}

/// The layer of a faded element is as large as what its descendants paint. A text shadow, even an
/// invisible one, makes it reach the edges of the viewport instead: both must look the same.
#[test]
fn opacity_layer_keeps_what_descendants_paint_outside() {
    let cases = [
        "<p style='position:absolute;left:-20px;top:50px;width:20px;height:20px;background:red'></p>",
        "<p style='position:relative;z-index:1;left:35px;width:20px;height:20px;background:red'></p>",
        "<p style='position:absolute;z-index:-1;top:-25px;width:20px;height:20px;background:red'></p>",
        "<p style='margin-left:-20px;width:80px;height:20px;background:red'></p>",
        "<p style='width:20px;height:20px;background:red;transform:translate(45px,-20px) rotate(45deg)'></p>",
        "<p style='width:20px;height:20px;box-shadow:30px 30px 12px 4px red;outline:9px solid lime;outline-offset:3px'></p>",
        "<p style='opacity:.5'><b style='position:absolute;left:50px;width:20px;height:20px;background:red;box-shadow:0 0 8px red'></b></p>",
        "<p style='font:20px sans-serif;white-space:nowrap'>Overflowing jÅgy text</p>",
        "<p style='font:20px sans-serif;line-height:4px;text-decoration:underline'>jÅgy</p>",
        "<p style='font:20px sans-serif;text-indent:-15px'>jÅ</p>",
        "<p style='font:20px sans-serif'>a<b style='box-shadow:0 0 0 30px red'>b</b></p>",
        "<p style='display:list-item;list-style:inside square;font:20px sans-serif'>a</p>",
        "<p style='display:list-item;font:20px sans-serif'>a</p>",
        "<p style='position:fixed;left:2px;top:2px;width:20px;height:20px;background:red'></p>",
        "<p style='overflow-x:clip;width:30px;height:20px'><b style='display:block;width:60px;height:70px;background:red'></b></p>",
        "<svg width=20 height=20 style='overflow:visible'><circle cx=30 cy=10 r=25 fill=red /></svg>",
    ];
    for child in cases {
        for style in ["", "transform:rotate(20deg) scale(.8);", "display:flex;"] {
            let render = |extra: &str| {
                let html = format!(
                    "<body style='margin:0;background:#fff'><style>p{{margin:0}}</style>\
                     <div style='position:relative;margin:30px;width:40px;height:40px;opacity:.5;background:#00f;{style}{extra}'>{child}</div>"
                );
                let mut document = doc(&html, 1.0);
                render_to_buffer::<VelloCpuImageRenderer, _>(
                    |scene| paint_scene(scene, &mut document, 1.0, CANVAS, CANVAS, 0, 0),
                    CANVAS,
                    CANVAS,
                )
            };
            let (tight, whole) = (render(""), render("text-shadow:0 0 transparent"));
            let differs = tight
                .iter()
                .zip(&whole)
                .filter(|(a, b)| a.abs_diff(**b) > 1);
            assert_eq!(differs.count(), 0, "{style} {child}");
        }
    }
}

#[test]
fn opacity_layer_is_not_larger_than_needed() {
    let layers = |style: &str, content: &str| {
        let scene = scene(&format!(
            "<body style='margin:0'><div style='margin:30px;width:20px;height:20px;opacity:.5;background:#00f;{style}'>{content}</div>",
        ));
        let clips = scene.commands.iter().filter_map(|c| match c {
            RenderCommand::PushLayer(layer) => Some(layer.clip.to_svg()),
            _ => None,
        });
        clips.collect::<Vec<String>>()
    };
    let child = "<p style='margin:0;height:9px;background:red'></p>";
    assert_eq!(
        layers("", child),
        ["M-1.5,-1.5 L21.5,-1.5 L21.5,21.5 L-1.5,21.5 Z"]
    );
    // One color needs none, anything drawn over it does
    assert!(layers("", "").is_empty());
    for style in [
        "box-shadow:0 0 0 1px red",
        "border:1px solid red",
        "outline:1px solid red",
        "background-image:linear-gradient(red,lime)",
        "display:list-item;list-style:inside square",
    ] {
        assert_eq!(layers(style, "").len(), 1, "{style}");
    }
    assert_eq!(layers("", "text").len(), 1);
    assert_eq!(layers("", "<input>").len(), 1);
}

/// A box of one color that fades without a layer looks like one in a layer
#[test]
fn a_fading_color_looks_the_same_without_a_layer() {
    for style in [
        "",
        "border-radius:50%",
        "transform:rotate(20deg) scale(.8)",
        "background:#00f8",
    ] {
        let render = |outside: &str, inside: &str| {
            let html = format!(
                "<body style='margin:0;background:#fff'><div style='margin:30px;width:40px;{outside}'>\
                 <div style='width:40px;height:40px;background:#00f;{style};{inside}'></div></div>"
            );
            let mut document = doc(&html, 1.0);
            render_to_buffer::<VelloCpuImageRenderer, _>(
                |scene| paint_scene(scene, &mut document, 1.0, CANVAS, CANVAS, 0, 0),
                CANVAS,
                CANVAS,
            )
        };
        let (layer, color) = (render("opacity:.4", ""), render("", "opacity:.4"));
        assert_ne!(color, render("", ""), "{style}: nothing fades");
        let differs = layer
            .iter()
            .zip(&color)
            .filter(|(a, b)| a.abs_diff(**b) > 1);
        assert_eq!(differs.count(), 0, "{style}");
    }
}

/// A long text finds the borders of its elements with an index, a short one without
#[test]
fn inline_borders_look_the_same_in_long_texts() {
    let render = |more: usize| {
        let html = format!(
            "<body style='margin:0;background:#fff'><style>a{{border:2px solid red;padding:0 3px;margin:0 2px}}u{{display:inline-block;width:9px;height:9px;background:lime}}</style>\
             <div style='width:120px;font:12px sans-serif'>a<a>b<a>c</a></a><a><u></u></a> <a dir=rtl>d<u></u></a><u></u><br><br><br><br><br><br><br><br>{}</div>",
            "<a><u></u></a> ".repeat(more)
        );
        let mut document = doc(&html, 1.0);
        render_to_buffer::<VelloCpuImageRenderer, _>(
            |scene| paint_scene(scene, &mut document, 1.0, CANVAS, CANVAS, 0, 0),
            CANVAS,
            60,
        )
    };
    let short = render(0);
    assert!(short.chunks(4).any(|p| p[0] > 250 && p[1] < 5));
    assert!(short == render(40));
}

#[test]
fn a_clip_does_not_cut_what_a_filter_adds() {
    let page = |outer: &str, inner: &str| {
        format!(
            "<html><body style='margin:0;background:#fff'>\
             <div style='margin:30px;width:60px;height:60px;{outer}'>\
             <div style='width:60px;height:60px;background:#06c;{inner}'></div></div></body></html>"
        )
    };
    for s in [1.0, 2.0] {
        // The blur of a box that clips its own overflow reaches out of it on all sides
        let open = page("", "filter:blur(6px)");
        let own_clip = page("", "filter:blur(6px);overflow:hidden");
        // That of a box around it cuts the blur at its edges, and nothing before them
        let outer_clip = page("overflow:hidden", "filter:blur(6px)");
        for (x, y) in [(27.0, 60.0), (92.0, 60.0), (60.0, 27.0), (60.0, 92.0)] {
            let blurred = sample(&open, s, x, y);
            assert!(blurred[0] < 250, "no blur at {x} {y}: {blurred:?}");
            assert_eq!(sample(&own_clip, s, x, y), blurred, "at {x} {y}");
            assert_eq!(sample(&outer_clip, s, x, y), [255; 3], "at {x} {y}");
        }
        for (x, y) in [(32.0, 60.0), (87.0, 60.0), (60.0, 32.0), (60.0, 87.0)] {
            let blurred = sample(&open, s, x, y);
            assert_eq!(sample(&own_clip, s, x, y), blurred, "at {x} {y}");
            assert_eq!(sample(&outer_clip, s, x, y), blurred, "at {x} {y}");
        }
    }
}

#[test]
fn filters_apply_to_inline_elements() {
    let page = |style: &str, content: &str| {
        format!(
            "<html><body style='margin:0;background:#fff;font:40px/60px monospace'>\
             a<span style='{style}'>{content}</span></body></html>"
        )
    };
    let painted = |html: &str| {
        let mut document = doc(html, 1.0);
        let pixels = render_to_buffer::<VelloCpuImageRenderer, _>(
            |scene| paint_scene(scene, &mut document, 1.0, CANVAS, CANVAS, 0, 0),
            CANVAS,
            CANVAS,
        );
        pixels
            .chunks_exact(4)
            .map(|color| [color[0], color[1], color[2]])
            .collect::<Vec<_>>()
    };
    let is_gray =
        |color: [u8; 3]| color[0].abs_diff(color[1]) < 3 && color[1].abs_diff(color[2]) < 3;

    // The text, its line, its box and what is in it, but nothing before it
    let block = "<i style='display:inline-block;width:20px;height:20px;background:#00f'></i>";
    let style = "color:red;text-decoration:underline;background:#fc0";
    let plain = painted(&page(style, &format!("b{block}")));
    let gray = painted(&page(
        &format!("{style};filter:grayscale(1)"),
        &format!("b{block}"),
    ));
    assert!(plain.iter().any(|&color| !is_gray(color)));
    assert!(gray.iter().all(|&color| is_gray(color)));
    for (a, b) in plain.iter().zip(&gray) {
        assert_eq!(*a == [255; 3], *b == [255; 3], "{a:?} {b:?}");
    }

    // Each thing is painted once, even with filters in filters
    let once = painted(&page("opacity:0.5", "b"));
    let nested = painted(&page(
        "filter:opacity(0.5)",
        "<b style='font-weight:400;filter:grayscale(0)'>b</b>",
    ));
    assert!(once.iter().any(|color| color[0] < 140));
    for (a, b) in once.iter().zip(&nested) {
        assert!(a[0].abs_diff(b[0]) < 3, "{a:?} {b:?}");
    }
}
