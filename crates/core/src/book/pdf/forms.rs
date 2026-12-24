//! Forms are pieces of a page that can be drawn many times, also by other forms. PDFium copies a form each time,
//! so a small file with a few forms that draw each other would use up all memory.

use std::collections::HashMap;

use super::objects::{Dict, Lexer, Object, Objects};

/// Content of a page with every form put in place, in bytes.
const MAX_CONTENT: u64 = 100 << 20;
/// Added for each time a form is drawn.
const FORM: u64 = 1 << 10;
const MAX_DEPTH: usize = 32;

/// Whether the forms on a page are small enough for PDFium.
pub fn are_drawable(objects: &Objects, page: &Dict) -> bool {
    let Some(resources) = objects.dict(page, "Resources") else { return true };
    if objects.dict(&resources, "XObject").is_none_or(|x| x.is_empty()) {
        return true;
    }
    let Some(content) = super::images::content(objects, page, MAX_CONTENT) else { return true };
    Forms { objects, known: HashMap::new() }.size(&content, &resources, 0).is_some()
}

struct Forms<'a> {
    objects: &'a Objects,
    /// `None` for one that is too large, or is being measured and so contains itself.
    known: HashMap<u32, Option<u64>>,
}

impl Forms<'_> {
    fn size(&mut self, content: &[u8], resources: &Dict, depth: usize) -> Option<u64> {
        let forms = self.objects.dict(resources, "XObject").unwrap_or_default();
        let mut size = content.len() as u64;
        let mut l = Lexer::new(content);
        let mut last = None;
        while size <= MAX_CONTENT && !l.at_end() {
            let next = l.next();
            match (&next, &last) {
                (Some(Object::Word(w)), Some(Object::Name(n))) if w == "Do" => {
                    if let Some(Object::Ref(id)) = forms.get(n) {
                        size += self.form(*id, resources, depth + 1)?;
                    }
                }
                (None, _) => l.skip_byte(),
                _ => {}
            }
            last = next;
        }
        (size <= MAX_CONTENT).then_some(size)
    }

    fn form(&mut self, id: u32, resources: &Dict, depth: usize) -> Option<u64> {
        if let Some(known) = self.known.get(&id) {
            return *known;
        }
        self.known.insert(id, None);
        if depth > MAX_DEPTH {
            return None;
        }
        let size = self.measure(id, resources, depth)?;
        self.known.insert(id, Some(size));
        Some(size)
    }

    fn measure(&mut self, id: u32, resources: &Dict, depth: usize) -> Option<u64> {
        let Some(stream) = self.objects.stream(&Object::Ref(id)) else { return Some(0) };
        if stream.dict.get("Subtype").and_then(Object::name) != Some("Form") {
            return Some(0);
        }
        let own = self.objects.dict(&stream.dict, "Resources").filter(|r| !r.is_empty());
        let Some(content) = self.objects.unpack_start(&stream, MAX_CONTENT) else { return Some(FORM) };
        Some(FORM + self.size(&content.bytes, own.as_ref().unwrap_or(resources), depth)?)
    }
}
