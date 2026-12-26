// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! "Image Occlusion Enhanced", a popular Anki add-on, keeps its masks as small SVG pictures that
//! its card templates lay over the picture with JavaScript. Funki does not run JavaScript. It reads
//! the masks once, while importing, and stores them as ordinary Funki occlusion shapes, so the
//! card works the same way with nothing to run.

use super::html::{self, Shape, ShapeKind, Token};

/// Marks an image in a card that still has to be turned into an occlusion card:
/// `<img src="picture" data-funki-ioe="0|question-mask|answer-mask">` (first number: 1 = answer face).
const MARK: &str = "data-funki-ioe";

/// A mask picture's shapes as fractions of its size. `question` is set for the shape(s) to guess.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskShape {
    pub kind: ShapeKind,
    pub question: bool,
}

/// The temporary `<img>` for one face; see [`resolve`].
pub fn pending_html(picture: &str, answer: bool, question_mask: &str, answer_mask: &str) -> String {
    let value = format!("{}|{}|{}", u8::from(answer), question_mask, answer_mask);
    format!("<img src=\"{}\" {MARK}=\"{}\">", html::escape(picture).replace('"', "&quot;"), html::escape(&value).replace('"', "&quot;"))
}

/// Mask files named by temporary images in `html`; the importer unpacks these.
pub fn mask_names(html_text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in html::tokenize(html_text) {
        if let Token::Tag(tag, _) = token
            && tag.name == "img"
            && let Some(value) = tag.attr(MARK)
        {
            out.extend(value.split('|').skip(1).filter(|n| !n.is_empty()).map(str::to_owned));
        }
    }
    out
}

/// Replaces each temporary image by a finished occlusion image. `read` returns a mask file's text.
/// `None` means some mask was missing or unreadable (the card would show nothing to guess).
pub fn resolve(html_text: &str, read: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(html_text.len());
    let mut last = 0;
    let base = html_text.as_ptr() as usize;
    for token in html::tokenize(html_text) {
        let Token::Tag(tag, raw) = token else { continue };
        if tag.name != "img" {
            continue;
        }
        let Some(value) = tag.attr(MARK) else { continue };
        let src = tag.attr("src")?;
        let mut parts = value.splitn(3, '|');
        let answer = parts.next()? == "1";
        let (question_mask, answer_mask) = (parts.next()?, parts.next().unwrap_or(""));
        let question = parse_mask(&read(question_mask)?)?;
        let guessed: Vec<&MaskShape> = question.iter().filter(|s| s.question).collect();
        if guessed.is_empty() {
            return None;
        }
        let mut shapes = Vec::new();
        if answer {
            // The answer mask holds the other shapes; the guessed one is shown as an outline.
            // An answer mask without shapes is normal: nothing else is covered.
            let others = read(answer_mask).and_then(|text| parse_mask(&text)).unwrap_or_default();
            shapes.extend(others.into_iter().map(|s| Shape { kind: s.kind, group: 0, hide_always: true }));
        } else {
            shapes.extend(question.iter().filter(|s| !s.question).map(|s| Shape { kind: s.kind.clone(), group: 0, hide_always: true }));
        }
        shapes.extend(guessed.iter().map(|s| Shape { kind: s.kind.clone(), group: 1, hide_always: false }));
        let at = raw.as_ptr() as usize - base;
        out.push_str(&html_text[last..at]);
        out.push_str(&html::occlusion_html(&src, 1, answer, &shapes));
        last = at + raw.len();
    }
    out.push_str(&html_text[last..]);
    Some(out)
}

fn number(text: &str) -> Option<f32> {
    let t = text.trim();
    let end = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))).unwrap_or(t.len());
    t[..end].parse::<f32>().ok().filter(|v| v.is_finite())
}

/// A 2-D transform `[a b c d e f]` as in SVG: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Affine([f32; 6]);

impl Affine {
    const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// `self` applied after `inner` (a parent's transform times a child's).
    fn then_inside(self, inner: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = inner.0;
        Affine([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }

    fn apply(self, (x, y): (f32, f32)) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// True when it only moves and stretches (no rotation or shear), so boxes stay boxes.
    fn keeps_axes(self) -> bool {
        self.0[1].abs() < 1e-4 && self.0[2].abs() < 1e-4
    }

    /// Reads an SVG `transform` list such as `translate(5 5) rotate(30 10 10)`.
    /// `None` when it holds something unknown, so a shape is never drawn in the wrong place.
    fn parse(text: &str) -> Option<Affine> {
        let mut total = Affine::IDENTITY;
        let mut rest = text.trim();
        while !rest.is_empty() {
            let open = rest.find('(')?;
            let close = rest[open..].find(')')? + open;
            let name = rest[..open].trim().trim_start_matches(',').trim();
            let args: Vec<f32> = rest[open + 1..close]
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|p| !p.is_empty())
                .map(|p| p.parse::<f32>().ok().filter(|v| v.is_finite()))
                .collect::<Option<_>>()?;
            let one = match (name, args.as_slice()) {
                ("matrix", [a, b, c, d, e, f]) => Affine([*a, *b, *c, *d, *e, *f]),
                ("translate", [x]) => Affine([1.0, 0.0, 0.0, 1.0, *x, 0.0]),
                ("translate", [x, y]) => Affine([1.0, 0.0, 0.0, 1.0, *x, *y]),
                ("scale", [s]) => Affine([*s, 0.0, 0.0, *s, 0.0, 0.0]),
                ("scale", [x, y]) => Affine([*x, 0.0, 0.0, *y, 0.0, 0.0]),
                ("rotate", [deg]) => Self::rotation(*deg, 0.0, 0.0),
                ("rotate", [deg, cx, cy]) => Self::rotation(*deg, *cx, *cy),
                ("skewX", [deg]) => Affine([1.0, 0.0, deg.to_radians().tan(), 1.0, 0.0, 0.0]),
                ("skewY", [deg]) => Affine([1.0, deg.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
                _ => return None,
            };
            total = total.then_inside(one);
            rest = rest[close + 1..].trim_start_matches(|c: char| c == ',' || c.is_whitespace());
        }
        Some(total)
    }

    fn rotation(deg: f32, cx: f32, cy: f32) -> Affine {
        let (sin, cos) = deg.to_radians().sin_cos();
        // Turn around (cx, cy): move it to the origin, rotate, move back.
        Affine([cos, sin, -sin, cos, cx - cos * cx + sin * cy, cy - sin * cx - cos * cy])
    }
}

/// A shape before it is turned into fractions of the picture.
enum Raw {
    Rect { x: f32, y: f32, w: f32, h: f32 },
    Ellipse { cx: f32, cy: f32, rx: f32, ry: f32 },
    Polygon(Vec<(f32, f32)>),
}

/// Corners of an ellipse, evenly spaced; enough for a turned ellipse to look smooth when masking.
fn ellipse_outline(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<(f32, f32)> {
    (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            (cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect()
}

/// Reads the rectangles, ellipses, circles and polygons of a mask SVG, with the `transform`s of the
/// shape and of the groups around it (move, scale, rotate, skew). A shape that is turned becomes a
/// polygon. `None` when the picture's size is unknown, a shape's transform is not understood, or
/// there are no shapes.
pub fn parse_mask(svg: &str) -> Option<Vec<MaskShape>> {
    // The picture's own coordinate box: x, y, width, height.
    let mut view: Option<(f32, f32, f32, f32)> = None;
    let mut raw_shapes: Vec<(Raw, bool)> = Vec::new();
    // One entry per open <g>/<svg>: the transform of everything inside it.
    let mut groups: Vec<(Affine, bool)> = Vec::new();
    let mut seen_svg = false;
    for token in html::tokenize(svg) {
        let Token::Tag(tag, raw) = token else { continue };
        let self_closing = raw.trim_end_matches('>').trim_end().ends_with('/');
        if tag.closing {
            if matches!(tag.name.as_str(), "g" | "svg" | "a") {
                groups.pop();
            }
            continue;
        }
        let attr = |n: &str| tag.attr(n).and_then(|v| number(&v));
        let parent = groups.last().map_or(Affine::IDENTITY, |g| g.0);
        let own = match tag.attr("transform") {
            Some(t) => Affine::parse(&t),
            None => Some(Affine::IDENTITY),
        };
        let class = tag.attr("class").unwrap_or_default();
        let question = class.split_whitespace().any(|c| c == "qshape");
        match tag.name.as_str() {
            "svg" | "g" | "a" => {
                if tag.name == "svg" && !seen_svg {
                    seen_svg = true;
                    let boxed = tag.attr("viewbox").and_then(|v| {
                        let n: Vec<f32> = v.split(|c: char| c == ',' || c.is_whitespace()).filter_map(number).collect();
                        (n.len() == 4).then(|| (n[0], n[1], n[2], n[3]))
                    });
                    view = boxed.or_else(|| attr("width").zip(attr("height")).map(|(w, h)| (0.0, 0.0, w, h)));
                }
                if !self_closing {
                    // A group whose transform is unknown poisons what is inside it.
                    let known = own.is_some() && groups.last().is_none_or(|g| g.1);
                    groups.push((parent.then_inside(own.unwrap_or(Affine::IDENTITY)), known));
                }
                continue;
            }
            _ => {}
        }
        let shape_transform = match own {
            Some(t) if groups.last().is_none_or(|g| g.1) => parent.then_inside(t),
            _ => {
                // Not understood: refuse the whole mask rather than cover the wrong part.
                if matches!(tag.name.as_str(), "rect" | "ellipse" | "circle" | "polygon") {
                    return None;
                }
                continue;
            }
        };
        let shape = match tag.name.as_str() {
            "rect" => match (attr("width"), attr("height")) {
                (Some(w), Some(h)) => Some(Raw::Rect { x: attr("x").unwrap_or(0.0), y: attr("y").unwrap_or(0.0), w, h }),
                _ => None,
            },
            "ellipse" => match (attr("cx"), attr("cy"), attr("rx"), attr("ry")) {
                (Some(cx), Some(cy), Some(rx), Some(ry)) => Some(Raw::Ellipse { cx, cy, rx, ry }),
                _ => None,
            },
            "circle" => match (attr("cx"), attr("cy"), attr("r")) {
                (Some(cx), Some(cy), Some(r)) => Some(Raw::Ellipse { cx, cy, rx: r, ry: r }),
                _ => None,
            },
            "polygon" => {
                let nums: Vec<f32> = tag
                    .attr("points")
                    .unwrap_or_default()
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|p| !p.is_empty())
                    .filter_map(number)
                    .collect();
                (nums.len() >= 6).then(|| Raw::Polygon(nums.chunks_exact(2).map(|c| (c[0], c[1])).collect()))
            }
            _ => None,
        };
        if let Some(shape) = shape {
            raw_shapes.push((place(shape, shape_transform), question));
        }
        if raw_shapes.len() >= 2000 {
            break;
        }
    }
    let (vx, vy, w, h) = view.filter(|(_, _, w, h)| *w > 0.0 && *h > 0.0)?;
    // Stay clear of the "values above 1.5 are pixels" rule used when drawing.
    let fx = |v: f32| ((v - vx) / w).clamp(-0.4, 1.4);
    let fy = |v: f32| ((v - vy) / h).clamp(-0.4, 1.4);
    let shapes: Vec<MaskShape> = raw_shapes
        .into_iter()
        .map(|(raw, question)| MaskShape {
            kind: match raw {
                Raw::Rect { x, y, w: rw, h: rh } => {
                    ShapeKind::Rect { left: fx(x), top: fy(y), width: (rw / w).clamp(0.0, 1.4), height: (rh / h).clamp(0.0, 1.4) }
                }
                Raw::Ellipse { cx, cy, rx, ry } => ShapeKind::Ellipse {
                    left: fx(cx - rx),
                    top: fy(cy - ry),
                    rx: (rx / w).clamp(0.0, 1.4),
                    ry: (ry / h).clamp(0.0, 1.4),
                },
                Raw::Polygon(points) => ShapeKind::Polygon(points.into_iter().map(|(x, y)| (fx(x), fy(y))).collect()),
            },
            question,
        })
        .collect();
    (!shapes.is_empty()).then_some(shapes)
}

/// Applies a transform. Boxes that only move or stretch stay boxes; anything turned becomes a polygon.
fn place(shape: Raw, t: Affine) -> Raw {
    if t == Affine::IDENTITY {
        return shape;
    }
    match shape {
        Raw::Rect { x, y, w, h } if t.keeps_axes() => {
            let (x1, y1) = t.apply((x, y));
            let (x2, y2) = t.apply((x + w, y + h));
            Raw::Rect { x: x1.min(x2), y: y1.min(y2), w: (x2 - x1).abs(), h: (y2 - y1).abs() }
        }
        Raw::Rect { x, y, w, h } => Raw::Polygon([(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|p| t.apply(p)).to_vec()),
        Raw::Ellipse { cx, cy, rx, ry } if t.keeps_axes() => {
            let (ncx, ncy) = t.apply((cx, cy));
            Raw::Ellipse { cx: ncx, cy: ncy, rx: rx * t.0[0].abs(), ry: ry * t.0[3].abs() }
        }
        Raw::Ellipse { cx, cy, rx, ry } => Raw::Polygon(ellipse_outline(cx, cy, rx, ry).into_iter().map(|p| t.apply(p)).collect()),
        Raw::Polygon(points) => Raw::Polygon(points.into_iter().map(|p| t.apply(p)).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const Q: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
 <g><title>Masks</title>
  <rect id="x-oa-1" height="10" width="50" y="20" x="100" stroke="#2D2D2D" fill="#FF7E7E" class="qshape"/>
  <rect stroke="#2D2D2D" id="x-oa-2" height="10" width="50" y="60" x="0" fill="#FFEBA2"/>
  <ellipse cx="50" cy="50" rx="20" ry="10" fill="#FFEBA2"/>
  <polygon points="0,0 100,0 100,50" fill="#FFEBA2"/>
 </g></svg>"##;
    const A: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><g><rect x="0" y="60" width="50" height="10" fill="#FFEBA2"/></g></svg>"##;

    fn read(name: &str) -> Option<String> {
        match name {
            "q.svg" => Some(Q.to_owned()),
            "a.svg" => Some(A.to_owned()),
            _ => None,
        }
    }

    #[test]
    fn masks_become_fractions_of_the_picture() {
        let shapes = parse_mask(Q).unwrap();
        assert_eq!(shapes.len(), 4);
        assert!(shapes[0].question && !shapes[1].question);
        assert_eq!(shapes[0].kind, ShapeKind::Rect { left: 0.5, top: 0.2, width: 0.25, height: 0.1 });
        assert_eq!(shapes[2].kind, ShapeKind::Ellipse { left: 0.15, top: 0.4, rx: 0.1, ry: 0.1 });
        assert_eq!(shapes[3].kind, ShapeKind::Polygon(vec![(0.0, 0.0), (0.5, 0.0), (0.5, 0.5)]));
    }

    #[test]
    fn transforms_of_shapes_and_groups_are_applied() {
        let moved = r#"<svg width="200" height="100"><g transform="translate(100 0)"><rect x="0" y="0" width="50" height="50" transform="scale(2)" class="qshape"/></g></svg>"#;
        let shapes = parse_mask(moved).unwrap();
        // scale(2) first: 0..100 wide and tall; then the group moves it 100 to the right.
        assert_eq!(shapes[0].kind, ShapeKind::Rect { left: 0.5, top: 0.0, width: 0.5, height: 1.0 });
        // A quarter turn about the middle of a 100x50 box becomes a polygon with moved corners.
        let turned = r#"<svg width="100" height="100"><rect x="25" y="40" width="50" height="20" transform="rotate(90 50 50)"/></svg>"#;
        let ShapeKind::Polygon(points) = &parse_mask(turned).unwrap()[0].kind else { panic!("a turned box is a polygon") };
        let expected = [(0.6, 0.25), (0.6, 0.75), (0.4, 0.75), (0.4, 0.25)];
        for (got, want) in points.iter().zip(expected) {
            assert!((got.0 - want.0).abs() < 1e-4 && (got.1 - want.1).abs() < 1e-4, "{points:?}");
        }
        // A turned ellipse is a smooth polygon.
        let oval = r#"<svg width="100" height="100"><ellipse cx="50" cy="50" rx="40" ry="10" transform="rotate(45 50 50)"/></svg>"#;
        let ShapeKind::Polygon(points) = &parse_mask(oval).unwrap()[0].kind else { panic!("polygon") };
        assert_eq!(points.len(), 48);
        // A viewBox with an offset moves everything to the picture's own corner.
        let boxed = r#"<svg viewBox="100 100 200 200" width="50" height="50"><rect x="100" y="100" width="100" height="50"/></svg>"#;
        assert_eq!(parse_mask(boxed).unwrap()[0].kind, ShapeKind::Rect { left: 0.0, top: 0.0, width: 0.5, height: 0.25 });
    }

    #[test]
    fn unknown_transforms_refuse_the_mask() {
        let odd = r#"<svg width="10" height="10"><rect width="5" height="5" transform="perspective(3)"/></svg>"#;
        assert!(parse_mask(odd).is_none());
        let odd_group = r#"<svg width="10" height="10"><g transform="wobble(1)"><rect width="5" height="5"/></g></svg>"#;
        assert!(parse_mask(odd_group).is_none());
    }

    #[test]
    fn transform_lists_follow_svg_rules() {
        // Written left to right, applied right to left: move after turning.
        let t = Affine::parse("translate(10, 0) rotate(90)").unwrap();
        let (x, y) = t.apply((1.0, 0.0));
        assert!((x - 10.0).abs() < 1e-4 && (y - 1.0).abs() < 1e-4);
        assert_eq!(Affine::parse("").unwrap(), Affine::IDENTITY);
        assert!(Affine::parse("scale(").is_none());
        assert!(Affine::parse("scale(a)").is_none());
        let m = Affine::parse("matrix(1 0 0 1 5 6)").unwrap();
        assert_eq!(m.apply((1.0, 1.0)), (6.0, 7.0));
        assert!(!Affine::parse("skewX(20)").unwrap().keeps_axes());
    }

    #[test]
    fn masks_without_a_size_or_shapes_are_refused() {
        assert!(parse_mask(r#"<svg><rect x="0" y="0" width="1" height="1"/></svg>"#).is_none());
        assert!(parse_mask(r#"<svg width="10" height="10"></svg>"#).is_none());
        assert!(parse_mask(r#"<svg viewBox="0 0 10 20"><rect width="5" height="5"/></svg>"#).is_some());
    }

    #[test]
    fn question_and_answer_faces_are_built_from_the_masks() {
        let front = resolve(&pending_html("pic.png", false, "q.svg", "a.svg"), &read).unwrap();
        let back = resolve(&format!("<div>Head</div>{}", pending_html("pic.png", true, "q.svg", "a.svg")), &read).unwrap();
        let blocks = html::to_blocks(&front);
        let html::Block::Occluded { src, shapes, active, reveal } = &blocks[0] else { panic!("occlusion expected") };
        assert_eq!((src.as_str(), *active, *reveal), ("pic.png", 1, false));
        assert_eq!(shapes.iter().filter(|s| s.group == 1).count(), 1);
        assert_eq!(shapes.iter().filter(|s| s.hide_always).count(), 3, "the other shapes stay covered");
        let blocks = html::to_blocks(&back);
        let Some(html::Block::Occluded { shapes, reveal, .. }) = blocks.iter().find(|b| matches!(b, html::Block::Occluded { .. })) else {
            panic!("occlusion expected")
        };
        assert!(*reveal);
        assert_eq!(shapes.iter().filter(|s| s.hide_always).count(), 1, "the answer mask lists the others");
    }

    #[test]
    fn a_missing_or_empty_mask_gives_no_card() {
        assert!(resolve(&pending_html("pic.png", false, "nope.svg", ""), &read).is_none());
        // Only the answer mask may be empty or missing; the question mask must hold the shape to guess.
        let no_question = r#"<svg width="10" height="10"><rect x="0" y="0" width="5" height="5"/></svg>"#;
        assert!(resolve(&pending_html("p.png", false, "z.svg", ""), &|_| Some(no_question.to_owned())).is_none());
    }

    #[test]
    fn an_answer_mask_without_shapes_is_fine() {
        let empty = r#"<svg width="200" height="100"><g></g></svg>"#;
        let read_empty = |n: &str| if n == "a.svg" { Some(empty.to_owned()) } else { read(n) };
        let back = resolve(&pending_html("pic.png", true, "q.svg", "a.svg"), &read_empty).unwrap();
        let blocks = html::to_blocks(&back);
        let html::Block::Occluded { shapes, .. } = &blocks[0] else { panic!("occlusion expected") };
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].group, 1);
    }

    #[test]
    fn mask_names_are_listed_for_unpacking() {
        let html_text = format!("x{}y", pending_html("pic.png", true, "q.svg", "a.svg"));
        assert_eq!(mask_names(&html_text), vec!["q.svg".to_owned(), "a.svg".to_owned()]);
        assert!(mask_names("<img src=\"a.png\">").is_empty());
    }
}
