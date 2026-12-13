//! What a pipeline needs to know of a SPIR-V module without a reflection
//! library: the input locations an entry point reads.

const MAGIC: u32 = 0x0723_0203;
const OP_ENTRY_POINT: u32 = 15;
const OP_VARIABLE: u32 = 59;
const OP_DECORATE: u32 = 71;
const DECORATION_LOCATION: u32 = 30;
const STORAGE_INPUT: u32 = 1;

/// The locations of the input variables entry point `entry` reads, sorted;
/// `None` when `spv` is not SPIR-V or has no such entry point. A shader
/// compiler leaves unread inputs out of an entry point's interface, so a
/// pipeline can declare only these attributes.
pub fn input_locations(spv: &[u8], entry: &str) -> Option<Vec<u32>> {
    if spv.len() % 4 != 0 {
        return None;
    }
    let words: Vec<u32> = spv.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
    if words.len() < 5 || words[0] != MAGIC {
        return None;
    }
    let mut interface = None;
    let mut locations = Vec::new();
    let mut inputs = Vec::new();
    let mut at = 5;
    while at < words.len() {
        let count = (words[at] >> 16) as usize;
        let op = words[at] & 0xffff;
        let instruction = words.get(at..at + count).filter(|_| count > 0)?;
        match op {
            OP_ENTRY_POINT => {
                let (name, rest) = string(&instruction[3..])?;
                if name == entry {
                    interface = Some(rest.to_vec());
                }
            }
            OP_DECORATE if instruction.len() >= 4 && instruction[2] == DECORATION_LOCATION => {
                locations.push((instruction[1], instruction[3]));
            }
            OP_VARIABLE if instruction.len() >= 4 && instruction[3] == STORAGE_INPUT => inputs.push(instruction[2]),
            _ => {}
        }
        at += count;
    }
    let interface = interface?;
    let mut read: Vec<u32> = (locations.into_iter())
        .filter(|(id, _)| interface.contains(id) && inputs.contains(id))
        .map(|(_, location)| location)
        .collect();
    read.sort_unstable();
    Some(read)
}

/// A literal string at the start of `words`, and the words after it.
fn string(words: &[u32]) -> Option<(String, &[u32])> {
    let mut bytes = Vec::new();
    for (i, word) in words.iter().enumerate() {
        for byte in word.to_le_bytes() {
            if byte == 0 {
                return Some((String::from_utf8(bytes).ok()?, &words[i + 1..]));
            }
            bytes.push(byte);
        }
    }
    None
}
