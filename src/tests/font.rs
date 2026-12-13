use crate::{
    serial::WriteTo,
    ui::{
        ArteryFont, FontError, ImageEncoding,
        font::{
            CP_UNICODE, FOOTER_LEN, FOOTER_MAGIC, HEADER_LEN, HEADER_MAGIC, HEADER_TAG, REAL_F32,
            checksum,
        },
    },
};

/// One variant of a test atlas: its glyphs, their code points and kern pairs.
struct Variant<'a> {
    name: &'a str,
    glyphs: &'a [[f32; 10]],
    codepoints: &'a [u32],
    kern: &'a [(u32, u32, f32)],
}

/// A minimal arfont with `variants` sharing one 64x32 image.
fn encode(variants: &[Variant], raw_bottom_up: bool) -> Vec<u8> {
    const VARIANT_HEADER_LEN: usize = 192;
    const IMAGE_HEADER_LEN: usize = 64;
    const GLYPH_LEN: usize = 48;
    const KERN_PAIR_LEN: usize = 16;

    let image_data = [7u8; 6];
    let pad = |len: usize| (len + 3) & !3;

    let variants_len: usize = variants
        .iter()
        .map(|v| {
            VARIANT_HEADER_LEN
                + pad(v.name.len() + 1)
                + v.glyphs.len() * GLYPH_LEN
                + v.kern.len() * KERN_PAIR_LEN
        })
        .sum();
    let images_len = IMAGE_HEADER_LEN + pad(image_data.len());

    let mut out = Vec::new();
    let o = &mut out;
    let u32s = |o: &mut Vec<u8>, values: &[u32]| {
        for v in values {
            v.write(o).unwrap();
        }
    };

    o.extend_from_slice(HEADER_TAG);
    u32s(o, &[HEADER_MAGIC, 1, 0, REAL_F32, 0, 0, 0, 0]);
    u32s(
        o,
        &[
            0,
            0,
            variants.len() as u32,
            variants_len as u32,
            1,
            images_len as u32,
            0,
            0,
        ],
    );
    u32s(o, &[0; 8]);
    assert_eq!(o.len(), HEADER_LEN);

    for v in variants {
        u32s(o, &[0, 400, CP_UNICODE, 6, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut metrics: [f32; 32] = [0.0; 32];
        metrics[..6].copy_from_slice(&[40.0, 4.0, 2.0, 1.8, -0.4, 2.4]);
        for m in metrics {
            m.write(o).unwrap();
        }
        u32s(
            o,
            &[
                v.name.len() as u32,
                0,
                v.glyphs.len() as u32,
                v.kern.len() as u32,
            ],
        );
        o.extend_from_slice(v.name.as_bytes());
        o.resize(pad(o.len() + 1), 0);
        for (g, &cp) in v.glyphs.iter().zip(v.codepoints) {
            u32s(o, &[cp, 0]);
            for value in g {
                value.write(o).unwrap();
            }
        }
        for &(a, b, advance) in v.kern {
            u32s(o, &[a, b]);
            advance.write(o).unwrap();
            0u32.write(o).unwrap(); // vertical advance
        }
    }

    let (encoding, orientation) = if raw_bottom_up { (1, -1) } else { (8, 0) };
    u32s(o, &[0, encoding, 64, 32, 4, 8, 6, 0]);
    (orientation as i32).write(o).unwrap();
    u32s(o, &[0, 0, 0, 0, 0, 0, image_data.len() as u32]);
    o.extend_from_slice(&image_data);
    o.resize(pad(o.len()), 0);

    let total = o.len() + FOOTER_LEN;
    u32s(o, &[0, FOOTER_MAGIC, 0, 0, 0, 0, total as u32]);
    let crc = checksum(o);
    crc.write(o).unwrap();
    out
}

fn single(
    glyphs: &[[f32; 10]],
    codepoints: &[u32],
    kern: &[(u32, u32, f32)],
    raw: bool,
) -> Vec<u8> {
    encode(
        &[Variant {
            name: "Test",
            glyphs,
            codepoints,
            kern,
        }],
        raw,
    )
}

const A: [f32; 10] = [0.1, -0.2, 1.1, 1.6, 3.5, 2.5, 14.5, 20.5, 1.2, 0.0];
/// Another glyph, told apart from `A` by its advance.
const B: [f32; 10] = [0.1, -0.2, 1.1, 1.6, 3.5, 2.5, 14.5, 20.5, 2.0, 0.0];

#[test]
fn parses_metrics_and_flips_to_y_down() {
    let file = single(
        &[A, A],
        &[b'A' as u32, 0x2014],
        &[(65, 0x2014, -0.2)],
        false,
    );
    let atlas = ArteryFont::parse(&file).unwrap();
    let font = &atlas.fonts[0];

    assert_eq!(font.name, "Test");
    assert_eq!(font.distance_range, 4.0);
    assert_eq!(font.ascender, -0.9);
    assert_eq!(font.descender, 0.2);
    assert_eq!(font.line_height, 1.2);

    for c in ['A', '—'] {
        let g = font.get_glyph(c);
        assert_eq!((g.left, g.right, g.advance), (0.05, 0.55, 0.6));
        assert_eq!((g.top, g.bottom), (-0.8, 0.1));
        assert_eq!((g.atlas_start.x, g.atlas_start.y), (3.5, 32.0 - 20.5));
        assert_eq!((g.atlas_end.x, g.atlas_end.y), (14.5, 32.0 - 2.5));
    }
    assert_eq!(font.get_glyph('°').advance, 0.0);
    assert!(!font.has_glyph('°') && font.has_glyph('—'));
    assert_eq!(font.kerning('A', '—'), -0.1);
    assert_eq!(font.kerning('—', 'A'), 0.0);

    assert_eq!(atlas.images[0].encoding, ImageEncoding::Png);
    assert_eq!(atlas.images[0].data, &[7; 6]);
}

#[test]
fn raw_bottom_up_image_is_not_flipped() {
    let file = single(&[A], &[b'A' as u32], &[], true);
    let atlas = ArteryFont::parse(&file).unwrap();
    let g = atlas.fonts[0].get_glyph('A');
    assert_eq!((g.atlas_start.y, g.atlas_end.y), (20.5, 2.5));
}

#[test]
fn rejects_damage() {
    let file = single(&[A], &[b'A' as u32], &[], false);
    let mut flipped = file.clone();
    flipped[HEADER_LEN + 70] ^= 1;
    assert_eq!(ArteryFont::parse(&flipped).err(), Some(FontError::Checksum));
    assert_eq!(
        ArteryFont::parse(&file[..file.len() - 4]).err(),
        Some(FontError::NotArteryFont)
    );
    assert_eq!(
        ArteryFont::parse(&file[..40]).err(),
        Some(FontError::Truncated)
    );
}

#[test]
fn combined_adds_only_missing_glyphs() {
    let file = encode(
        &[
            Variant {
                name: "Text",
                glyphs: &[A, A],
                codepoints: &[b'A' as u32, 0x2014],
                kern: &[(65, 0x2014, -0.2)],
            },
            Variant {
                name: "Icons",
                glyphs: &[B, B, B, B],
                codepoints: &[b'A' as u32, b'Z' as u32, 0x2014, 0xe0f5],
                kern: &[],
            },
        ],
        false,
    );
    let atlas = ArteryFont::parse(&file).unwrap();
    let font = atlas.combined(&["Text", "Icons"]).unwrap();

    assert_eq!(font.name, "Text");
    // The first variant keeps its own glyphs; the others fill the gaps.
    assert_eq!(font.get_glyph('A').advance, 0.6);
    assert_eq!(font.get_glyph('—').advance, 0.6);
    assert_eq!(font.get_glyph('Z').advance, 1.0);
    assert_eq!(font.get_glyph('\u{e0f5}').advance, 1.0);
    assert_eq!(font.kerning('A', '—'), -0.1);
    assert!(atlas.combined(&["Text", "Missing"]).is_none());
}

#[test]
fn only_a_visible_character_falls_back() {
    let file = single(&[A], &[b'?' as u32], &[], false);
    let font = ArteryFont::parse(&file).unwrap().font("Test").unwrap();

    assert_eq!(font.get_glyph('x').advance, 0.6, "a letter it lacks draws '?'");
    // `Text` lays out a zero-width space for an empty run.
    assert_eq!(font.get_glyph('\u{200B}').advance, 0.0);
    assert_eq!(font.get_glyph('\u{FEFF}').advance, 0.0);
    assert_eq!(font.get_glyph('\n').advance, 0.0);
}
