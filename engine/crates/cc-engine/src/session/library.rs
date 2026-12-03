//! The library of blocks a person keeps from one garment to the next, in levels: groups, categories, lines
//! if they help, styles, and in each style a place for each part of the garment with the blocks made for it.
//! Blocks and structures are project files; a block can be in several styles and is still one block.

use super::{files, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::base64;
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::more::{clean_tag, KINDS};
use cc_core::project::clean_name;
use std::sync::Arc;

pub const LEVELS: &[&str] = &["group", "category", "line", "style", "place"];
const MAX_ITEMS: usize = 5_000;
/// Two hundred kilobytes of PNG are enough for a picture the size of a stamp.
const MAX_PICTURE: usize = 300_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: Id,
    /// The level it is at, by its place in `LEVELS`, and what it is in.
    level: usize,
    parent: Option<Id>,
    name: String,
    picture: Arc<str>,
    /// A place is for a part of the garment.
    kind: usize,
    tag: String,
    blocks: Vec<Id>,
    /// The structure a style is built on, as a project file.
    structure: Option<Arc<str>>,
    hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    id: Id,
    name: String,
    picture: Arc<str>,
    text: Arc<str>,
    hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub prevent: bool,
    protect: bool,
    items: Vec<Item>,
    blocks: Vec<Block>,
}

fn check_picture(text: &str) -> Result<Arc<str>, CommandError> {
    let png = base64::decode(text).ok().filter(|b| b.is_empty() || b.starts_with(b"\x89PNG"));
    match png {
        Some(_) if text.len() <= MAX_PICTURE => Ok(text.into()),
        _ => Err(CommandError::bad("the picture must be a small PNG in base64")),
    }
}

impl Library {
    fn new_id(&self) -> Id {
        let items = self.items.iter().map(|i| i.id);
        items.chain(self.blocks.iter().map(|b| b.id)).max().unwrap_or(0) + 1
    }

    fn item(&mut self, id: Id) -> Result<&mut Item, CommandError> {
        self.items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| CommandError::not_found("item of the library", id))
    }

    fn place(&mut self, id: Id) -> Result<&mut Item, CommandError> {
        match self.item(id)? {
            i if i.level == 4 => Ok(i),
            i => Err(CommandError::refused(format!(
                "'{}' is a {}, not a place for blocks",
                i.name, LEVELS[i.level]
            ))),
        }
    }

    fn block(&self, id: Id) -> Result<&Block, CommandError> {
        self.blocks.iter().find(|b| b.id == id).ok_or_else(|| CommandError::not_found("block", id))
    }

    /// Everything under an item, itself first.
    fn under(&self, id: Id) -> Vec<Id> {
        let mut out = vec![id];
        let mut k = 0;
        while k < out.len() {
            let above = Some(out[k]);
            out.extend(self.items.iter().filter(|i| i.parent == above).map(|i| i.id));
            k += 1;
        }
        out
    }

    fn tidy(&mut self) {
        let items = &self.items;
        self.blocks.retain(|b| items.iter().any(|i| i.blocks.contains(&b.id)));
    }

    pub fn summary(&self) -> Json {
        Json::obj()
            .with("blocks", self.blocks.len().into())
            .with("prevent", self.prevent.into())
            .with("protect", self.protect.into())
    }

    fn json(&self, texts: bool) -> Json {
        let ids = |l: &[Id]| Json::Arr(l.iter().map(|&i| i.into()).collect());
        let items = self.items.iter().map(|i| {
            let json = Json::obj()
                .with("id", i.id.into())
                .with("level", Json::str(LEVELS[i.level]))
                .with("parent", i.parent.map_or(Json::Null, Json::from))
                .with("name", Json::str(&i.name))
                .with("picture", Json::str(&*i.picture))
                .with("kind", Json::str(KINDS[i.kind]))
                .with("tag", Json::str(&i.tag))
                .with("blocks", ids(&i.blocks))
                .with("hidden", i.hidden.into());
            match &i.structure {
                Some(text) if texts => json.with("structure", Json::str(&**text)),
                own => json.with("structured", own.is_some().into()),
            }
        });
        let blocks = self.blocks.iter().map(|b| {
            let json = Json::obj()
                .with("id", b.id.into())
                .with("name", Json::str(&b.name))
                .with("picture", Json::str(&*b.picture))
                .with("hidden", b.hidden.into());
            if texts {
                json.with("text", Json::str(&*b.text))
            } else {
                json
            }
        });
        Json::obj()
            .with("prevent", self.prevent.into())
            .with("protect", self.protect.into())
            .with("items", Json::Arr(items.collect()))
            .with("blocks", Json::Arr(blocks.collect()))
    }

    pub fn to_json(&self) -> Json {
        self.json(true)
    }

    pub fn read(&mut self, json: &Json) -> Result<(), CommandError> {
        let wrong = |what: &str| CommandError::refused(format!("the library is damaged: {what}"));
        let flag = |j: &Json, k: &str| j.get(k).and_then(Json::as_bool).unwrap_or(false);
        let text = |j: &Json, k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let list = |k: &str| json.get(k).and_then(Json::as_array).unwrap_or(&[]);
        let mut out =
            Library { prevent: flag(json, "prevent"), protect: flag(json, "protect"), ..Library::default() };
        if list("items").len() > MAX_ITEMS || list("blocks").len() > MAX_ITEMS {
            return Err(wrong("it is too long"));
        }
        for b in list("blocks") {
            let id = b.get("id").and_then(Json::as_u32).filter(|id| *id > 0 && out.block(*id).is_err());
            let project = text(b, "text");
            files::read(&project)?;
            out.blocks.push(Block {
                id: id.ok_or_else(|| wrong("a block has no identifier of its own"))?,
                name: clean_name(&text(b, "name")),
                picture: check_picture(&text(b, "picture"))?,
                text: project.into(),
                hidden: flag(b, "hidden"),
            });
        }
        for i in list("items") {
            let id = i.get("id").and_then(Json::as_u32).filter(|id| *id > 0);
            let id = id.filter(|id| out.block(*id).is_err() && !out.items.iter().any(|x| x.id == *id));
            let level = LEVELS
                .iter()
                .position(|l| *l == text(i, "level"))
                .ok_or_else(|| wrong("an unknown level"))?;
            let parent = i.get("parent").and_then(Json::as_u32);
            // What holds it comes before it, so nothing can be inside itself.
            let above = parent.and_then(|p| out.items.iter().find(|x| x.id == p)).map(|x| x.level);
            if !fits(level, above) || parent.is_some() != above.is_some() {
                return Err(wrong("an item is not where it can be"));
            }
            let mut blocks = Vec::new();
            for b in i.get("blocks").and_then(Json::as_array).unwrap_or(&[]) {
                let b = b.as_u32().filter(|b| out.block(*b).is_ok() && !blocks.contains(b));
                blocks.push(b.ok_or_else(|| wrong("a place names a block that is not there"))?);
            }
            let structure = i.get("structure").and_then(Json::as_str);
            if let Some(s) = structure {
                files::read(s)?;
            }
            out.items.push(Item {
                id: id.ok_or_else(|| wrong("an item has no identifier of its own"))?,
                level,
                parent,
                name: clean_name(&text(i, "name")),
                picture: check_picture(&text(i, "picture"))?,
                kind: KINDS.iter().position(|k| *k == text(i, "kind")).unwrap_or(KINDS.len() - 1),
                tag: clean_tag(&text(i, "tag")),
                blocks,
                structure: structure.map(Into::into),
                hidden: flag(i, "hidden"),
            });
        }
        out.tidy();
        *self = out;
        Ok(())
    }
}

/// What can be inside what: a category in a group, a line in a category, a style in either, a place in a
/// style.
fn fits(level: usize, above: Option<usize>) -> bool {
    matches!((level, above), (0, None) | (1, Some(0)) | (2, Some(1)) | (3, Some(1 | 2)) | (4, Some(3)))
}

impl Session {
    /// A stamp of some pieces on the mannequin, or of the whole garment.
    fn small_picture(&mut self, pieces: Option<Vec<Id>>) -> Arc<str> {
        if self.doc.patterns.is_empty() {
            return "".into();
        }
        let before = std::mem::replace(&mut self.seeing.look.alone, pieces);
        let png = self.snapshot("three-quarter", 180, 240, false);
        self.seeing.look.alone = before;
        base64::encode(&png).into()
    }

    fn may_change(&self) -> Result<(), CommandError> {
        if self.desk.library.protect {
            return Err(CommandError::refused(
                "the library is protected: library.settings lets it change again",
            ));
        }
        Ok(())
    }

    fn library_add(&mut self, a: &Args<'_>) -> CommandResult {
        self.may_change()?;
        let level = a.choice("level")?.and_then(|l| LEVELS.iter().position(|x| *x == l)).unwrap_or(0);
        let parent = a.id("parent")?;
        let above = match parent {
            Some(id) => Some(self.desk.library.item(id)?.level),
            None => None,
        };
        if !fits(level, above) {
            return Err(CommandError::refused(
                "a category goes in a group, a line in a category, a style in a line or a category, and a place in a style",
            ));
        }
        if self.desk.library.items.len() >= MAX_ITEMS {
            return Err(CommandError::refused("the library is full"));
        }
        let kind =
            a.choice("kind")?.and_then(|k| KINDS.iter().position(|x| *x == k)).unwrap_or(KINDS.len() - 1);
        let tag = clean_tag(a.text("tag")?.unwrap_or(""));
        let same = |i: &&mut Item| level == 4 && i.parent == parent && (i.kind, &i.tag) == (kind, &tag);
        if let Some(there) = self.desk.library.items.iter_mut().find(same) {
            // The same part of the same style again takes the place of what was there.
            there.blocks.clear();
            let id = there.id;
            self.desk.library.tidy();
            return Ok(Json::obj().with("item", id.into()));
        }
        let name = match a.text("name")?.filter(|n| !n.trim().is_empty()) {
            Some(n) => clean_name(n),
            None if level == 4 => clean_name(&format!("{} {tag}", KINDS[kind])),
            None => return Err(CommandError::bad("it needs a name")),
        };
        let picture = match a.text("picture")? {
            Some(p) => check_picture(p)?,
            None if level == 3 => self.small_picture(None),
            None => "".into(),
        };
        let structure = if level == 3 { self.block_text(None, None).ok().map(|t| t.0.into()) } else { None };
        let id = self.desk.library.new_id();
        let item = Item {
            id,
            level,
            parent,
            name,
            picture,
            kind,
            tag,
            blocks: Vec::new(),
            structure,
            hidden: false,
        };
        self.desk.library.items.push(item);
        // A style of a garment with a structure has a place for each of its boxes.
        if level == 3 {
            for b in self.doc.more.modular.boxes.clone() {
                let l = &mut self.desk.library;
                let name = clean_name(&format!("{} {}", KINDS[b.kind], b.tag));
                let (kind, tag, parent) = (b.kind, b.tag, Some(id));
                let id = l.new_id();
                l.items.push(Item {
                    id,
                    level: 4,
                    parent,
                    name,
                    picture: "".into(),
                    kind,
                    tag,
                    blocks: Vec::new(),
                    structure: None,
                    hidden: false,
                });
            }
        }
        Ok(Json::obj().with("item", id.into()))
    }

    fn library_add_block(&mut self, a: &Args<'_>) -> CommandResult {
        self.may_change()?;
        let place = a.need_id("place")?;
        self.desk.library.place(place)?;
        let (text, own, picture) = match a.text("text")? {
            Some(text) => {
                let doc = files::read(text)?;
                if !doc.more.modular.boxes.iter().any(|b| !b.patterns.is_empty()) {
                    return Err(CommandError::refused("that file has no block"));
                }
                (text.to_string(), doc.name.clone(), "".into())
            }
            None => {
                let id = a
                    .need_id("box")
                    .map_err(|_| CommandError::bad("give a box of the garment or the text of a block"))?;
                let (text, name) = self.block_text(Some(id), a.text("name")?)?;
                let inside = self.doc.more.modular.find(id).map(|b| b.patterns.clone());
                (text, name, self.small_picture(inside))
            }
        };
        let picture = match a.text("picture")? {
            Some(p) => check_picture(p)?,
            None => picture,
        };
        let name = clean_name(a.text("name")?.filter(|n| !n.trim().is_empty()).unwrap_or(&own));
        let l = &mut self.desk.library;
        if let Some(old) = a.id("replace")? {
            // The same block, made again: every style that shares it has the new one.
            let b = l
                .blocks
                .iter_mut()
                .find(|b| b.id == old)
                .ok_or_else(|| CommandError::not_found("block", old))?;
            (b.name, b.text) = (name, text.into());
            if !picture.is_empty() {
                b.picture = picture;
            }
            return Ok(Json::obj().with("block", old.into()));
        }
        if l.blocks.len() >= MAX_ITEMS {
            return Err(CommandError::refused("the library is full"));
        }
        let id = l.new_id();
        l.blocks.push(Block { id, name, picture, text: text.into(), hidden: false });
        l.place(place)?.blocks.push(id);
        Ok(Json::obj().with("block", id.into()))
    }

    /// Puts together the garment of a style: its structure, with the first block shown of each place.
    fn library_start(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("style")?;
        let l = &self.desk.library;
        let style = l.items.iter().find(|i| i.id == id && i.level == 3);
        let style = style.ok_or_else(|| CommandError::not_found("style", id))?;
        let text = style.structure.clone();
        let text = text
            .ok_or_else(|| CommandError::refused("that style has no structure: it was made without one"))?;
        let texts: Vec<Arc<str>> = l
            .items
            .iter()
            .filter(|i| i.parent == Some(id) && !i.hidden)
            .filter_map(|i| l.blocks.iter().find(|b| i.blocks.contains(&b.id) && !b.hidden))
            .map(|b| b.text.clone())
            .collect();
        if self.doc.patterns.is_empty() && self.doc.more.modular.boxes.is_empty() {
            self.doc.more.modular.style.clear();
        } else if !self.doc.more.modular.boxes.is_empty() {
            return Err(CommandError::refused("the garment already has a structure; start a new one first"));
        }
        self.open_structure(&text)?;
        for t in &texts {
            self.put_block(t, None, true)?;
        }
        Ok(Json::obj().with("blocks", texts.len().into()))
    }

    pub(super) fn query_library(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "library.list" => Ok(self.desk.library.json(false)),
            "library.block" => a.need_id("block").and_then(|id| {
                let b = self.desk.library.block(id)?;
                Ok(Json::obj()
                    .with("text", Json::str(&*b.text))
                    .with("extension", Json::str(cc_core::project::EXTENSION)))
            }),
            "module.save" => (|| {
                let (text, name) = self.block_text(a.id("box")?, a.text("name")?)?;
                Ok(Json::obj()
                    .with("text", Json::str(text))
                    .with("name", Json::str(name))
                    .with("extension", Json::str(cc_core::project::EXTENSION)))
            })(),
            _ => return None,
        })
    }

    pub(super) fn edit_library(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "library.use" => (|| {
                let text = self.desk.library.block(a.need_id("block")?)?.text.clone();
                self.put_block(&text, a.id("box")?, a.flag("anyway")?.unwrap_or(false))
            })(),
            "library.start" => self.library_start(a),
            _ => return None,
        })
    }

    pub(super) fn session_library(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "library.add" => self.library_add(a),
            "library.add-block" => self.library_add_block(a),
            "library.update" => (|| {
                self.may_change()?;
                let id = a.need_id("item")?;
                let picture = match (a.text("picture")?, a.flag("photo")?.unwrap_or(false)) {
                    (Some(p), _) => Some(check_picture(p)?),
                    (None, true) => Some(self.small_picture(None)),
                    _ => None,
                };
                let (name, hidden) = (a.text("name")?.map(clean_name), a.flag("hidden")?);
                let l = &mut self.desk.library;
                if let Some(b) = l.blocks.iter_mut().find(|b| b.id == id) {
                    b.name = name.unwrap_or_else(|| b.name.clone());
                    b.picture = picture.unwrap_or_else(|| b.picture.clone());
                    b.hidden = hidden.unwrap_or(b.hidden);
                    return Ok(Json::obj());
                }
                let i = l.item(id)?;
                i.name = name.unwrap_or_else(|| i.name.clone());
                i.picture = picture.unwrap_or_else(|| i.picture.clone());
                i.hidden = hidden.unwrap_or(i.hidden);
                Ok(Json::obj())
            })(),
            "library.delete" => (|| {
                self.may_change()?;
                let id = a.need_id("item")?;
                let l = &mut self.desk.library;
                l.item(id)?;
                let gone = l.under(id);
                l.items.retain(|i| !gone.contains(&i.id));
                l.tidy();
                Ok(Json::obj())
            })(),
            "library.copy-line" => (|| {
                self.may_change()?;
                let id = a.need_id("item")?;
                let l = &mut self.desk.library;
                if l.item(id)?.level != 2 {
                    return Err(CommandError::refused("that is not a line"));
                }
                let mut now: Vec<(Id, Id)> = Vec::new();
                for old in l.under(id) {
                    let mut copy = l.item(old)?.clone();
                    copy.id = l.new_id();
                    copy.parent = copy.parent.map(|p| now.iter().find(|n| n.0 == p).map_or(p, |n| n.1));
                    now.push((old, copy.id));
                    l.items.push(copy);
                }
                let made = now[0].1;
                let name = match a.text("name")? {
                    Some(n) => clean_name(n),
                    None => clean_name(&self.language.copy_of(&self.desk.library.item(made)?.name)),
                };
                self.desk.library.item(made)?.name = name;
                Ok(Json::obj().with("item", made.into()))
            })(),
            "library.share-block" => (|| {
                self.may_change()?;
                let (block, place) = (a.need_id("block")?, a.need_id("place")?);
                let l = &mut self.desk.library;
                l.block(block)?;
                let p = l.place(place)?;
                if p.blocks.contains(&block) {
                    return Err(CommandError::refused("that block is there already"));
                }
                p.blocks.push(block);
                Ok(Json::obj())
            })(),
            "library.delete-block" => (|| {
                self.may_change()?;
                let (block, place) = (a.need_id("block")?, a.id("place")?);
                let l = &mut self.desk.library;
                l.block(block)?;
                if let Some(id) = place {
                    l.place(id)?;
                }
                let here = l.items.iter_mut().filter(|i| place.is_none_or(|p| p == i.id));
                here.for_each(|i| i.blocks.retain(|b| *b != block));
                l.tidy();
                Ok(Json::obj())
            })(),
            "library.settings" => (|| {
                let (prevent, protect) = (a.flag("prevent")?, a.flag("protect")?);
                let l = &mut self.desk.library;
                (l.prevent, l.protect) = (prevent.unwrap_or(l.prevent), protect.unwrap_or(l.protect));
                Ok(Json::obj())
            })(),
            _ => return None,
        })
    }
}
