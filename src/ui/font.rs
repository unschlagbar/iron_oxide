//! Fonts in the Artery Atlas Font format (`.arfont`) written by msdf-atlas-gen,
//! see <https://github.com/Chlumsky/artery-font-format>.

use std::{
    error, fmt,
    io::{self, Cursor},
    rc::Rc,
    str,
};

use crate::{
    primitives::Vec2,
    serial::{ReadFrom, ReadLen},
    ui::materials::MatType,
};

pub(crate) const HEADER_TAG: &[u8; 16] = b"ARTERY/FONT\0\0\0\0\0";
pub(crate) const HEADER_MAGIC: u32 = 0x4d27_6a5c;
pub(crate) const FOOTER_MAGIC: u32 = 0x55cc_b363;
pub(crate) const REAL_F32: u32 = 0x14;
pub(crate) const HEADER_LEN: usize = 112;
pub(crate) const FOOTER_LEN: usize = 32;

pub(crate) const CP_UNICODE: u32 = 1;
const ORIENTATION_BOTTOM_UP: i32 = -1;
const IMAGE_SRGB: u32 = 1;
const IMAGE_LINEAR_MASK: u32 = 2;

const MISSING: RawGlyph = RawGlyph {
    left: 0.0,
    top: 0.0,
    right: 0.0,
    bottom: 0.0,
    atlas_start: Vec2::zero(),
    atlas_end: Vec2::zero(),
    advance: 0.0,
};

/// Format characters that draw nothing: the zero-width space `Text` lays out
/// for an empty run, joiners, direction marks, the word joiner and the byte
/// order mark. An atlas without them must not draw the fallback in their place.
fn is_invisible(char: char) -> bool {
    matches!(char, '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')
}

/// One font variant of an atlas. All metrics are in em with y pointing down,
/// so `ascender` is negative and `descender` positive.
#[derive(Clone)]
pub struct Font {
    pub name: String,
    direct: [RawGlyph; 256],
    /// Sorted, parallel to `glyphs`; only codepoints `>= DIRECT`.
    codepoints: Vec<u32>,
    glyphs: Vec<RawGlyph>,
    /// Drawn for a character the atlas does not hold, so the gap shows: the
    /// replacement character, or `?` without one.
    fallback: RawGlyph,
    /// Sorted by `left << 32 | right`.
    kerning: Vec<(u64, f32)>,
    /// The widest digit's advance in em: every digit's, in tabular figures.
    pub digit_advance: f32,
    /// Distance between two lines
    pub line_height: f32,
    pub ascender: f32,
    pub descender: f32,
    /// Width of the distance field in atlas pixels.
    pub distance_range: f32,
    /// Whether the font is a bitmap font
    pub bitmap: bool,
}

impl Font {
    #[cfg(test)]
    pub(crate) fn empty() -> Self {
        Self {
            name: String::new(),
            direct: [MISSING; 256],
            codepoints: Vec::new(),
            glyphs: Vec::new(),
            fallback: MISSING,
            kerning: Vec::new(),
            digit_advance: 0.0,
            line_height: 1.0,
            ascender: -1.0,
            descender: 0.0,
            distance_range: 1.0,
            bitmap: false,
        }
    }

    /// The glyph for `char`, or `None` when the atlas doesn't hold it.
    pub fn glyph(&self, char: char) -> Option<&RawGlyph> {
        let c = char as u32;
        if (c as usize) < 256 {
            let glyph = &self.direct[c as usize];
            (glyph.advance != 0.0 || char == ' ').then_some(glyph)
        } else {
            let i = self.codepoints.binary_search(&c).ok()?;
            Some(&self.glyphs[i])
        }
    }

    /// The glyph for `char`; the fallback for a visible character the atlas
    /// does not hold.
    pub fn get_glyph(&self, char: char) -> &RawGlyph {
        match self.glyph(char) {
            Some(glyph) => glyph,
            None if char.is_control() || is_invisible(char) => &MISSING,
            None => &self.fallback,
        }
    }

    pub fn has_glyph(&self, char: char) -> bool {
        let c = char as u32;
        if (c as usize) < 256 {
            self.direct[c as usize].advance != 0.0
        } else {
            self.codepoints.binary_search(&c).is_ok()
        }
    }

    /// Advance correction in em between `left` and the `right` that follows it.
    pub fn kerning(&self, left: char, right: char) -> f32 {
        if self.kerning.is_empty() {
            return 0.0;
        }
        let key = (left as u64) << 32 | right as u64;
        match self.kerning.binary_search_by_key(&key, |&(k, _)| k) {
            Ok(i) => self.kerning[i].1,
            Err(_) => 0.0,
        }
    }

    /// Adds the glyphs of `other` this font lacks, at their code points.
    /// Both must sample the same atlas image.
    fn add_glyphs(&mut self, other: &Font) {
        for (own, theirs) in self.direct.iter_mut().zip(&other.direct) {
            if own.advance == 0.0 {
                *own = *theirs;
            }
        }
        for (&codepoint, glyph) in other.codepoints.iter().zip(&other.glyphs) {
            if let Err(i) = self.codepoints.binary_search(&codepoint) {
                self.codepoints.insert(i, codepoint);
                self.glyphs.insert(i, *glyph);
            }
        }
    }

    pub fn material(&self) -> MatType {
        if self.bitmap {
            MatType::Bitmap
        } else {
            MatType::MSDF
        }
    }
}

impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Font").field("name", &self.name).finish()
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct RawGlyph {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// Atlas pixels, origin at the top left of the image.
    pub atlas_start: Vec2<f32>,
    pub atlas_end: Vec2<f32>,
    /// Horizontal advance after placing this glyph
    pub advance: f32,
}

/// A parsed `.arfont`: its font variants and the atlas images they sample.
/// Images borrow their encoded bytes from the input.
pub struct ArteryFont<'a> {
    pub fonts: Vec<Rc<Font>>,
    pub images: Vec<FontImage<'a>>,
}

impl<'a> ArteryFont<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, FontError> {
        let len = data.len();
        if len < HEADER_LEN + FOOTER_LEN {
            return Err(FontError::Truncated);
        }

        let c = &mut Cursor::new(&data[len - FOOTER_LEN..]);
        let _salt = u32::read(c)?;
        let footer_magic = u32::read(c)?;
        let _reserved = <[u32; 4]>::read(c)?;
        let total_len = u32::read(c)?;
        let stored_checksum = u32::read(c)?;
        if footer_magic != FOOTER_MAGIC {
            return Err(FontError::NotArteryFont);
        }
        if total_len as usize != len {
            return Err(FontError::Truncated);
        }
        if checksum(&data[..len - 4]) != stored_checksum {
            return Err(FontError::Checksum);
        }

        let c = &mut Cursor::new(&data[..len - FOOTER_LEN]);
        if &<[u8; 16]>::read(c)? != HEADER_TAG || u32::read(c)? != HEADER_MAGIC {
            return Err(FontError::NotArteryFont);
        }
        let _version = u32::read(c)?;
        let _flags = u32::read(c)?;
        if u32::read(c)? != REAL_F32 {
            return Err(FontError::Unsupported("real type other than f32"));
        }
        let _reserved = <[u32; 4]>::read(c)?;
        let _metadata_format = u32::read(c)?;
        let metadata_len = u32::read(c)?;
        let variant_count = u32::read(c)?;
        let variants_len = u32::read(c)? as u64;
        let image_count = u32::read(c)?;
        let images_len = u32::read(c)? as u64;
        let _appendix_count = u32::read(c)?;
        let _appendices_len = u32::read(c)?;
        let _reserved = <[u32; 8]>::read(c)?;
        <()>::read_len(c, stored_len(metadata_len))?;
        let variants_start = c.position();

        // Images come after the variants, but a glyph's atlas position depends on
        // the orientation of the image it is in.
        c.set_position(variants_start + variants_len);
        let images = (0..image_count)
            .map(|_| FontImage::read(c))
            .collect::<Result<Vec<_>, _>>()?;
        if c.position() != variants_start + variants_len + images_len {
            return Err(FontError::Corrupt);
        }

        c.set_position(variants_start);
        let fonts = (0..variant_count)
            .map(|_| Font::read(c, &images).map(Rc::new))
            .collect::<Result<Vec<_>, _>>()?;
        if c.position() != variants_start + variants_len {
            return Err(FontError::Corrupt);
        }

        Ok(Self { fonts, images })
    }

    pub fn font(&self, name: &str) -> Option<Rc<Font>> {
        self.fonts.iter().find(|f| f.name == name).cloned()
    }

    /// The first named variant with the glyphs of the others added where it
    /// has none, such as an icon font in the same image, so one text can hold
    /// both. Metrics, kerning and the fallback are the first's.
    pub fn combined(&self, names: &[&str]) -> Option<Rc<Font>> {
        let (first, rest) = names.split_first()?;
        let mut font = Font::clone(&*self.font(first)?);
        for name in rest {
            font.add_glyphs(&*self.font(name)?);
        }
        Some(Rc::new(font))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageEncoding {
    /// Uncompressed rows of `channels` bytes per pixel.
    Raw,
    Bmp,
    Tiff,
    Png,
    Tga,
    Unknown(u32),
}

#[derive(Debug, Clone, Copy)]
pub struct FontImage<'a> {
    pub encoding: ImageEncoding,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    /// Only meaningful for [`ImageEncoding::Raw`]; encoded formats are top-down.
    pub bottom_up: bool,
    pub data: &'a [u8],
}

impl<'a> FontImage<'a> {
    fn read(c: &mut Cursor<&'a [u8]>) -> Result<Self, FontError> {
        let _flags = u32::read(c)?;
        let encoding = match u32::read(c)? {
            1 => ImageEncoding::Raw,
            4 => ImageEncoding::Bmp,
            5 => ImageEncoding::Tiff,
            8 => ImageEncoding::Png,
            9 => ImageEncoding::Tga,
            other => ImageEncoding::Unknown(other),
        };
        let width = u32::read(c)?;
        let height = u32::read(c)?;
        let channels = u32::read(c)?;
        let _pixel_format = u32::read(c)?;
        let _image_type = u32::read(c)?;
        let _row_length = u32::read(c)?;
        let orientation = i32::read(c)?;
        let bottom_up = encoding == ImageEncoding::Raw && orientation == ORIENTATION_BOTTOM_UP;
        let _child_images = u32::read(c)?;
        let _texture_flags = u32::read(c)?;
        let _reserved = <[u32; 3]>::read(c)?;
        let metadata_len = u32::read(c)?;
        let data_len = u32::read(c)?;
        <()>::read_len(c, stored_len(metadata_len))?;
        let data_len = data_len as usize;
        let data = <&[u8]>::read_len(c, data_len)?;
        <()>::read_len(c, data_len.next_multiple_of(4) - data_len)?;

        Ok(Self {
            encoding,
            width,
            height,
            channels,
            bottom_up,
            data,
        })
    }
}

impl Font {
    /// One variant, whose glyphs sit in `images`.
    fn read(c: &mut Cursor<&[u8]>, images: &[FontImage<'_>]) -> Result<Self, FontError> {
        let _flags = u32::read(c)?;
        let _weight = u32::read(c)?;
        if u32::read(c)? != CP_UNICODE {
            return Err(FontError::Unsupported(
                "glyphs not keyed by unicode codepoint",
            ));
        }
        let image_type = u32::read(c)?;
        let _fallback_variant = u32::read(c)?;
        let _fallback_glyph = u32::read(c)?;
        let _reserved = <[u32; 6]>::read(c)?;

        let _font_size = f32::read(c)?;
        let distance_range = f32::read(c)?;
        let em = f32::read(c)?;
        let ascender = f32::read(c)?;
        let descender = f32::read(c)?;
        let line_height = f32::read(c)?;
        let _underline_y = f32::read(c)?;
        let _underline_thickness = f32::read(c)?;
        let _distance_range_middle = f32::read(c)?;
        let _reserved = <[f32; 23]>::read(c)?;
        let s = if em > 0.0 { 1.0 / em } else { 1.0 };

        let name_len = u32::read(c)?;
        let metadata_len = u32::read(c)?;
        let glyph_count = u32::read(c)?;
        let kern_count = u32::read(c)?;
        let name = String::read_len(c, name_len as usize)?;
        <()>::read_len(c, stored_len(name_len) - name_len as usize)?;
        <()>::read_len(c, stored_len(metadata_len))?;

        let mut direct = [MISSING; 256];
        let mut wide = Vec::new();
        for _ in 0..glyph_count {
            let codepoint = u32::read(c)?;
            let image = u32::read(c)?;
            let [left, bottom, right, top] = <[f32; 4]>::read(c)?;
            let [atlas_left, atlas_bottom, atlas_right, atlas_top] = <[f32; 4]>::read(c)?;
            let advance = f32::read(c)?;
            let _vertical_advance = f32::read(c)?;

            let (atlas_start, atlas_end) = if atlas_right > atlas_left {
                let image = images.get(image as usize).ok_or(FontError::Corrupt)?;
                // Bounds are y-up; flip them for an image whose first row is its top.
                let (start_y, end_y) = if image.bottom_up {
                    (atlas_top, atlas_bottom)
                } else {
                    let height = image.height as f32;
                    (height - atlas_top, height - atlas_bottom)
                };
                (
                    Vec2::new(atlas_left, start_y),
                    Vec2::new(atlas_right, end_y),
                )
            } else {
                (Vec2::zero(), Vec2::zero())
            };

            let glyph = RawGlyph {
                left: left * s,
                top: -top * s,
                right: right * s,
                bottom: -bottom * s,
                atlas_start,
                atlas_end,
                advance: advance * s,
            };

            if (codepoint as usize) < 256 {
                direct[codepoint as usize] = glyph;
            } else {
                wide.push((codepoint, glyph));
            }
        }
        wide.sort_unstable_by_key(|&(c, _)| c);
        let (codepoints, glyphs): (Vec<u32>, Vec<RawGlyph>) = wide.into_iter().unzip();
        let digit_advance = ('0'..='9')
            .map(|d| direct[d as usize].advance)
            .fold(0.0, f32::max);
        let fallback = match codepoints.binary_search(&(char::REPLACEMENT_CHARACTER as u32)) {
            Ok(i) => glyphs[i],
            Err(_) => direct['?' as usize],
        };

        let mut kerning = Vec::new();
        for _ in 0..kern_count {
            let key = (u32::read(c)? as u64) << 32 | u32::read(c)? as u64;
            kerning.push((key, f32::read(c)? * s));
            let _vertical_advance = f32::read(c)?;
        }
        kerning.sort_unstable_by_key(|&(k, _)| k);

        Ok(Self {
            name,
            direct,
            codepoints,
            glyphs,
            fallback,
            kerning,
            digit_advance,
            line_height: line_height * s,
            ascender: -ascender * s,
            descender: -descender * s,
            distance_range,
            bitmap: matches!(image_type, IMAGE_SRGB | IMAGE_LINEAR_MASK),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontError {
    Truncated,
    NotArteryFont,
    Checksum,
    /// A length or offset inside the file does not add up.
    Corrupt,
    Unsupported(&'static str),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("arfont: file is truncated"),
            Self::NotArteryFont => f.write_str("arfont: not an artery font file"),
            Self::Checksum => f.write_str("arfont: checksum mismatch"),
            Self::Corrupt => f.write_str("arfont: inconsistent section lengths"),
            Self::Unsupported(what) => write!(f, "arfont: unsupported {what}"),
        }
    }
}

impl error::Error for FontError {}

impl From<io::Error> for FontError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::InvalidData => Self::Corrupt,
            _ => Self::Truncated,
        }
    }
}

/// Bytes a string of `len` takes in the file: nul terminated and padded to 4,
/// nothing at all when empty.
fn stored_len(len: u32) -> usize {
    match len {
        0 => 0,
        len => (len as usize + 1).next_multiple_of(4),
    }
}

/// CRC-32 (IEEE) without the final inversion, as the format stores it.
pub(crate) fn checksum(data: &[u8]) -> u32 {
    !crc32fast::hash(data)
}
