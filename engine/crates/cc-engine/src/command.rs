//! The command registry: the one list of everything that can be done to a garment.
//!
//! The interface's menus, palette and shortcuts, the command line and the MCP server are all
//! views of this list, so nothing can be done in one of them that cannot be done in the others.

use cc_core::json::Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    /// A length in millimetres.
    Length,
    /// An angle in degrees.
    Angle,
    Number,
    Integer,
    Bool,
    Text,
    /// The identifier of a pattern, point, seam or fabric.
    Id,
    /// One of a fixed list of words.
    Choice(&'static [&'static str]),
    /// A list of `[x, y]` points in millimetres.
    Points,
    /// A list of `[x, y, z]` places of the fitting room in millimetres.
    Places,
    /// A list of identifiers.
    Ids,
    /// A colour as `#rrggbb`.
    Color,
}

#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: ParamKind,
    pub required: bool,
    /// English and Spanish descriptions.
    pub about: (&'static str, &'static str),
}

/// What running a command does to the session, which decides how it is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Reads only.
    Query,
    /// Changes the garment: recorded for undo.
    Edit,
    /// Moves the cloth or the history without changing the garment's definition.
    Session,
}

#[derive(Clone, Copy, Debug)]
pub struct CommandSpec {
    /// Stable identifier, `group.verb`. Never renamed once released.
    pub id: &'static str,
    /// English and Spanish titles, as shown in menus and in the undo history.
    pub title: (&'static str, &'static str),
    /// English and Spanish one-line descriptions.
    pub about: (&'static str, &'static str),
    pub params: &'static [Param],
    pub effect: Effect,
    /// Catalogue entries this command implements, fully or in part.
    pub catalog: &'static [&'static str],
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandError {
    /// A short stable word for programs: `unknown-command`, `bad-argument`, `not-found`, `refused`.
    pub code: &'static str,
    /// A sentence for people.
    pub message: String,
}

impl CommandError {
    pub fn new(code: &'static str, message: impl Into<String>) -> CommandError {
        CommandError { code, message: message.into() }
    }

    pub fn bad(message: impl Into<String>) -> CommandError {
        CommandError::new("bad-argument", message)
    }

    pub fn not_found(what: &str, id: u32) -> CommandError {
        CommandError::new("not-found", format!("there is no {what} with id {id}"))
    }

    pub fn refused(message: impl Into<String>) -> CommandError {
        CommandError::new("refused", message)
    }

    pub fn to_json(&self) -> Json {
        Json::obj().with("code", Json::str(self.code)).with("message", Json::str(&self.message))
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CommandError {}

pub type CommandResult = Result<Json, CommandError>;

/// Reads a command's arguments, checking each against its declared parameter.
pub struct Args<'a> {
    spec: &'a CommandSpec,
    json: &'a Json,
}

impl<'a> Args<'a> {
    /// Checks that `json` is an object and names no parameter the command does not have.
    pub fn new(spec: &'a CommandSpec, json: &'a Json) -> Result<Args<'a>, CommandError> {
        let fields = match json {
            Json::Null => &[][..],
            Json::Obj(fields) => &fields[..],
            _ => return Err(CommandError::bad("the arguments must be an object")),
        };
        for (key, _) in fields {
            if key != "gesture" && !spec.params.iter().any(|p| p.name == key) {
                let known: Vec<&str> = spec.params.iter().map(|p| p.name).collect();
                return Err(CommandError::bad(format!(
                    "{} has no argument '{key}' (it takes: {})",
                    spec.id,
                    if known.is_empty() { "none".to_string() } else { known.join(", ") }
                )));
            }
        }
        for p in spec.params.iter().filter(|p| p.required) {
            if json.get(p.name).is_none_or(Json::is_null) {
                return Err(CommandError::bad(format!("{} needs the argument '{}'", spec.id, p.name)));
            }
        }
        Ok(Args { spec, json })
    }

    /// Whether the argument was given at all.
    pub fn has(&self, name: &str) -> bool {
        self.json.get(name).is_some_and(|v| !v.is_null())
    }

    fn raw(&self, name: &str) -> Option<&'a Json> {
        debug_assert!(
            self.spec.params.iter().any(|p| p.name == name),
            "{} does not declare '{name}'",
            self.spec.id
        );
        self.json.get(name).filter(|v| !v.is_null())
    }

    fn wrong(&self, name: &str, expected: &str) -> CommandError {
        CommandError::bad(format!("the argument '{name}' of {} must be {expected}", self.spec.id))
    }

    /// A finite number within `[lo, hi]`, or `None` when the argument was not given.
    pub fn number(&self, name: &str, lo: f32, hi: f32) -> Result<Option<f32>, CommandError> {
        let Some(v) = self.raw(name) else {
            return Ok(None);
        };
        match v.as_f32() {
            Some(n) if n.is_finite() && n >= lo && n <= hi => Ok(Some(n)),
            _ => Err(self.wrong(name, &format!("a number from {lo} to {hi}"))),
        }
    }

    /// A required number: the registry guarantees it is present.
    pub fn need_number(&self, name: &str, lo: f32, hi: f32) -> Result<f32, CommandError> {
        self.number(name, lo, hi)?.ok_or_else(|| self.wrong(name, "given"))
    }

    pub fn id(&self, name: &str) -> Result<Option<u32>, CommandError> {
        let Some(v) = self.raw(name) else {
            return Ok(None);
        };
        match v.as_u32() {
            Some(n) if n > 0 => Ok(Some(n)),
            _ => Err(self.wrong(name, "an identifier (a whole number above zero)")),
        }
    }

    /// An identifier, if the command has such an argument and it was given one.
    pub fn id_if_any(&self, name: &str) -> Option<u32> {
        self.json.get(name).and_then(Json::as_u32)
    }

    pub fn ids_if_any(&self, name: &str) -> Vec<u32> {
        let list = self.json.get(name).and_then(Json::as_array).unwrap_or(&[]);
        list.iter().filter_map(Json::as_u32).collect()
    }

    pub fn need_id(&self, name: &str) -> Result<u32, CommandError> {
        self.id(name)?.ok_or_else(|| self.wrong(name, "given"))
    }

    pub fn integer(&self, name: &str, lo: i64, hi: i64) -> Result<Option<i64>, CommandError> {
        let Some(v) = self.raw(name) else {
            return Ok(None);
        };
        match v.as_i64() {
            Some(n) if n >= lo && n <= hi => Ok(Some(n)),
            _ => Err(self.wrong(name, &format!("a whole number from {lo} to {hi}"))),
        }
    }

    pub fn flag(&self, name: &str) -> Result<Option<bool>, CommandError> {
        match self.raw(name) {
            None => Ok(None),
            Some(v) => v.as_bool().map(Some).ok_or_else(|| self.wrong(name, "true or false")),
        }
    }

    pub fn text(&self, name: &str) -> Result<Option<&'a str>, CommandError> {
        match self.raw(name) {
            None => Ok(None),
            Some(v) => v.as_str().map(Some).ok_or_else(|| self.wrong(name, "text")),
        }
    }

    /// One of the words the parameter declares.
    pub fn choice(&self, name: &str) -> Result<Option<&'a str>, CommandError> {
        let Some(word) = self.text(name)? else {
            return Ok(None);
        };
        let options = self.spec.params.iter().find(|p| p.name == name).and_then(|p| match p.kind {
            ParamKind::Choice(o) => Some(o),
            _ => None,
        });
        match options {
            Some(o) if o.contains(&word) => Ok(Some(word)),
            Some(o) => Err(self.wrong(name, &format!("one of: {}", o.join(", ")))),
            None => Ok(Some(word)),
        }
    }

    /// A list of points, each a pair of finite numbers within ten metres of the origin.
    pub fn points(&self, name: &str, max: usize) -> Result<Option<Vec<cc_core::math::Vec2>>, CommandError> {
        let Some(v) = self.raw(name) else {
            return Ok(None);
        };
        let wrong = || self.wrong(name, "a list of [x, y] points in millimetres");
        let list = v.as_array().ok_or_else(wrong)?;
        if list.len() > max {
            return Err(self.wrong(name, &format!("a list of at most {max} points")));
        }
        let mut out = Vec::with_capacity(list.len());
        for item in list {
            match item.as_array() {
                Some([x, y]) => match (x.as_f32(), y.as_f32()) {
                    (Some(x), Some(y))
                        if x.is_finite() && y.is_finite() && x.abs() <= 10_000.0 && y.abs() <= 10_000.0 =>
                    {
                        out.push(cc_core::math::v2(x, y));
                    }
                    _ => return Err(wrong()),
                },
                _ => return Err(wrong()),
            }
        }
        Ok(Some(out))
    }

    /// A list of places of the fitting room.
    pub fn places(&self, name: &str, max: usize) -> Result<Vec<cc_core::math::Vec3>, CommandError> {
        let Some(v) = self.raw(name) else {
            return Ok(Vec::new());
        };
        let wrong = || self.wrong(name, "a list of [x, y, z] places in millimetres");
        let near = |n: &Json| n.as_f32().filter(|n| n.is_finite() && n.abs() <= 10_000.0).ok_or_else(wrong);
        let list = v.as_array().filter(|l| l.len() <= max).ok_or_else(wrong)?;
        let place = |item: &Json| match item.as_array() {
            Some([x, y, z]) => Ok(cc_core::math::v3(near(x)?, near(y)?, near(z)?)),
            _ => Err(wrong()),
        };
        list.iter().map(place).collect()
    }

    pub fn ids(&self, name: &str, max: usize) -> Result<Vec<u32>, CommandError> {
        let Some(v) = self.raw(name) else {
            return Ok(Vec::new());
        };
        let wrong = || self.wrong(name, "a list of identifiers");
        let list = v.as_array().filter(|l| l.len() <= max).ok_or_else(wrong)?;
        list.iter().map(|i| i.as_u32().ok_or_else(wrong)).collect()
    }

    /// The token that groups the steps of one drag into a single undo entry.
    pub fn gesture(&self) -> Option<&'a str> {
        self.json.get("gesture").and_then(Json::as_str)
    }
}

impl ParamKind {
    pub fn key(&self) -> &'static str {
        match self {
            ParamKind::Length => "length",
            ParamKind::Angle => "angle",
            ParamKind::Number => "number",
            ParamKind::Integer => "integer",
            ParamKind::Bool => "bool",
            ParamKind::Text => "text",
            ParamKind::Id => "id",
            ParamKind::Choice(_) => "choice",
            ParamKind::Points => "points",
            ParamKind::Places => "places",
            ParamKind::Ids => "ids",
            ParamKind::Color => "color",
        }
    }

    /// The JSON Schema fragment for a value of this kind.
    pub fn schema(&self) -> Json {
        let ty = |t: &str| Json::obj().with("type", Json::str(t));
        match self {
            ParamKind::Length | ParamKind::Angle | ParamKind::Number => ty("number"),
            ParamKind::Integer => ty("integer"),
            ParamKind::Id => ty("integer").with("minimum", Json::int(1)),
            ParamKind::Bool => ty("boolean"),
            ParamKind::Text => ty("string"),
            ParamKind::Color => ty("string").with("pattern", Json::str("^#[0-9a-fA-F]{6}$")),
            ParamKind::Choice(options) => {
                ty("string").with("enum", Json::Arr(options.iter().map(|o| Json::str(*o)).collect()))
            }
            ParamKind::Ids => ty("array").with("items", Json::obj().with("type", Json::str("integer"))),
            ParamKind::Points | ParamKind::Places => {
                let n = if *self == ParamKind::Points { 2 } else { 3 };
                let item = ty("array").with("items", ty("number"));
                ty("array").with("items", item.with("minItems", Json::int(n)).with("maxItems", Json::int(n)))
            }
        }
    }
}

impl CommandSpec {
    /// The command described as data, for the interface, `commands` listings and MCP clients.
    pub fn to_json(&self) -> Json {
        let params = self
            .params
            .iter()
            .map(|p| {
                let mut o = Json::obj()
                    .with("name", Json::str(p.name))
                    .with("kind", Json::str(p.kind.key()))
                    .with("required", p.required.into())
                    .with(
                        "about",
                        Json::obj().with("en", Json::str(p.about.0)).with("es", Json::str(p.about.1)),
                    );
                if let ParamKind::Choice(options) = p.kind {
                    o.set("options", Json::Arr(options.iter().map(|x| Json::str(*x)).collect()));
                }
                o
            })
            .collect();
        Json::obj()
            .with("id", Json::str(self.id))
            .with(
                "title",
                Json::obj().with("en", Json::str(self.title.0)).with("es", Json::str(self.title.1)),
            )
            .with(
                "about",
                Json::obj().with("en", Json::str(self.about.0)).with("es", Json::str(self.about.1)),
            )
            .with(
                "effect",
                Json::str(match self.effect {
                    Effect::Query => "query",
                    Effect::Edit => "edit",
                    Effect::Session => "session",
                }),
            )
            .with("params", Json::Arr(params))
            .with("catalog", Json::Arr(self.catalog.iter().map(|k| Json::str(*k)).collect()))
    }

    /// JSON Schema of the command's arguments object.
    pub fn args_schema(&self) -> Json {
        let mut props = Json::obj();
        for p in self.params {
            props.set(p.name, p.kind.schema().with("description", Json::str(p.about.0)));
        }
        Json::obj()
            .with("type", Json::str("object"))
            .with("properties", props)
            .with(
                "required",
                Json::Arr(self.params.iter().filter(|p| p.required).map(|p| Json::str(p.name)).collect()),
            )
            .with("additionalProperties", false.into())
    }
}
