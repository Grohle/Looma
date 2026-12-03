//! The MCP server: `looma-cli mcp` speaks the Model Context Protocol over standard input
//! and output (JSON-RPC 2.0, one message per line), so an assistant can design a garment.
//!
//! It keeps one session for as long as it runs. Its tools are few and general: `execute` runs any
//! command of the registry, so the assistant can do everything the application can, and
//! `snapshot` lets it see the result.

use cc_engine::registry::{self, COMMANDS};
use cc_engine::{CommandSpec, Json, Session, VERSION};
use std::io::{BufRead, Write};

/// Protocol revision this server speaks, and older ones it accepts from a client.
const PROTOCOL: &str = "2025-06-18";
const OLDER_PROTOCOLS: [&str; 2] = ["2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Looma designs garments: flat patterns are drawn in 2D, sewn edge to edge, arranged around a \
mannequin and draped by a cloth simulation. Everything a person can do is a command: call list_commands to see them with their \
arguments, then execute (or batch). Lengths are millimetres, angles degrees. Patterns, points, seams and fabrics are referred to \
by numeric id; an edge of a pattern is named by the id of the corner point it starts at (outlines run counter-clockwise). \
Start with new_project (optionally with a block such as t-shirt) or open_project, check your work with inspect and doctor, call \
drape to simulate, and snapshot to see the fitting room. Nothing is written to disk until save_project or export.";

pub fn serve() -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    let mut server = Server { session: Session::new(), path: None };
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("cannot read standard input: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match Json::parse(&line) {
            Err(e) => Some(error(Json::Null, -32700, &format!("parse error: {e}"))),
            Ok(Json::Arr(batch)) => {
                let replies: Vec<Json> = batch.iter().filter_map(|m| server.handle(m)).collect();
                if replies.is_empty() {
                    None
                } else {
                    Some(Json::Arr(replies))
                }
            }
            Ok(message) => server.handle(&message),
        };
        if let Some(reply) = reply {
            let mut text = reply.to_compact();
            text.push('\n');
            // The client closing its end is how a session ends, not a failure.
            if out.write_all(text.as_bytes()).and_then(|()| out.flush()).is_err() {
                break;
            }
        }
    }
    Ok(())
}

fn error(id: Json, code: i64, message: &str) -> Json {
    Json::obj()
        .with("jsonrpc", Json::str("2.0"))
        .with("id", id)
        .with("error", Json::obj().with("code", Json::int(code)).with("message", Json::str(message)))
}

fn result(id: Json, result: Json) -> Json {
    Json::obj().with("jsonrpc", Json::str("2.0")).with("id", id).with("result", result)
}

struct Server {
    session: Session,
    /// The project file the session was opened from or last saved to.
    path: Option<String>,
}

struct Tool {
    name: &'static str,
    about: &'static str,
    /// `(name, JSON type, required, description)`.
    params: &'static [(&'static str, &'static str, bool, &'static str)],
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "new_project",
        about: "Start a new garment, replacing the one in the session. Optionally add a garment block drafted to the mannequin.",
        params: &[
            ("name", "string", false, "Name of the garment."),
            ("body", "string", false, "Mannequin: female or male."),
            ("block", "string", false, "A block to start from: t-shirt, skirt, dress or trousers."),
        ],
    },
    Tool {
        name: "open_project",
        about: "Open a .looma project file into the session, replacing the garment in it.",
        params: &[("path", "string", true, "Path of the .looma file.")],
    },
    Tool {
        name: "save_project",
        about: "Write the garment to a .looma project file. Without a path, saves where it was opened from.",
        params: &[("path", "string", false, "Path to save to; must end in .looma.")],
    },
    Tool {
        name: "list_commands",
        about: "List the commands that execute accepts, with their arguments. Pass a group (pattern, point, points, edge, notch, note, seam, tack, pin, elastic, fabric, avatar, prop, block, sim, edit, project, export, catalog) to list only that group.",
        params: &[("group", "string", false, "Only commands whose id starts with this group.")],
    },
    Tool {
        name: "execute",
        about: "Run one command on the garment. Edits can be undone with the edit.undo command.",
        params: &[("command", "string", true, "Command id, for example pattern.add-rectangle."), ("args", "object", false, "The command's arguments.")],
    },
    Tool {
        name: "batch",
        about: "Run several commands in order. Stops at the first that fails and undoes the ones before it, so the garment is never left half changed.",
        params: &[("steps", "array", true, "List of {\"command\": id, \"args\": {...}} objects.")],
    },
    Tool { name: "inspect", about: "Describe the garment: patterns with ids, sizes, edges and their lengths, seams, fabrics, mannequin, and the state of the drape.", params: &[] },
    Tool { name: "doctor", about: "Check the garment for problems and how to fix them.", params: &[] },
    Tool {
        name: "drape",
        about: "Simulate the cloth on the mannequin: until it comes to rest, or for a number of frames of 1/60 s. frames 0 puts the pieces back as arranged.",
        params: &[("frames", "integer", false, "Frames to simulate; leave out to drape until rest.")],
    },
    Tool {
        name: "snapshot",
        about: "Render the fitting room and return the picture. Optionally also writes it to a .png file.",
        params: &[
            ("view", "string", false, "front, back, left, right or three-quarter (default)."),
            ("width", "integer", false, "Pixels across, 64 to 2048 (default 600)."),
            ("height", "integer", false, "Pixels down, 64 to 2048 (default 800)."),
            ("wireframe", "boolean", false, "Draw the mesh's triangles."),
            ("path", "string", false, "Also write the picture here; must end in .png."),
        ],
    },
    Tool {
        name: "export",
        about: "Write the garment to a file: .repack (a Repackshot project, ready to render), .obj, .glb, .stl or .ply (the draped 3D garment), .svg, .dxf, .dwg, .plt or .pdf (the flat patterns, true size) or .csv (the table of pieces).",
        params: &[("path", "string", true, "Where to write; the extension chooses the format."), ("avatar", "boolean", false, "Include the mannequin in a 3D file.")],
    },
    Tool {
        name: "import_model",
        about: "Bring a 3D model file into the garment: as the mannequin (a standing body with its arms away from its sides) or as an object such as a button or a zipper pull. Reads OBJ, STL, PLY, glTF and GLB.",
        params: &[
            ("path", "string", true, "Path of the model file."),
            ("as", "string", true, "mannequin or object."),
            ("unit", "string", false, "Unit the file is drawn in: auto (default), mm, cm, m or in."),
            ("up", "string", false, "Axis that points up in the file: y (default) or z."),
        ],
    },
    Tool {
        name: "search_catalog",
        about: "Search the catalogue of garment-design functions and see which ones this version builds.",
        params: &[("query", "string", false, "Words to look for."), ("area", "string", false, "Limit to one area."), ("limit", "integer", false, "Most entries to return.")],
    },
];

impl Tool {
    fn to_json(&self) -> Json {
        let mut props = Json::obj();
        for (name, ty, _, about) in self.params {
            props.set(name, Json::obj().with("type", Json::str(*ty)).with("description", Json::str(*about)));
        }
        let schema = Json::obj()
            .with("type", Json::str("object"))
            .with("properties", props)
            .with("required", Json::Arr(self.params.iter().filter(|p| p.2).map(|p| Json::str(p.0)).collect()))
            .with("additionalProperties", false.into());
        Json::obj()
            .with("name", Json::str(self.name))
            .with("description", Json::str(self.about))
            .with("inputSchema", schema)
    }
}

/// What a tool hands back: text for the model, optional structured data, optional picture.
struct Output {
    text: String,
    data: Option<Json>,
    png: Option<Vec<u8>>,
}

impl Output {
    fn json(data: Json) -> Output {
        Output { text: data.to_pretty(), data: Some(data), png: None }
    }

    fn text(text: impl Into<String>) -> Output {
        Output { text: text.into(), data: None, png: None }
    }
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn has_extension(path: &str, extension: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn write_file(path: &str, bytes: &[u8]) -> Result<(), String> {
    let tmp = format!("{path}.tmp-{}", std::process::id());
    let outcome = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if outcome.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    outcome.map_err(|e| format!("cannot write {path}: {e}"))
}

impl Server {
    /// Answers one JSON-RPC message; notifications get no answer.
    fn handle(&mut self, message: &Json) -> Option<Json> {
        let id = message.get("id").cloned();
        let Some(method) = message.get("method").and_then(Json::as_str) else {
            return id.map(|id| error(id, -32600, "not a request: no method"));
        };
        let id = id?;
        let params = message.get("params").cloned().unwrap_or(Json::obj());
        Some(match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Json::as_str).unwrap_or(PROTOCOL);
                let version =
                    if asked == PROTOCOL || OLDER_PROTOCOLS.contains(&asked) { asked } else { PROTOCOL };
                result(
                    id,
                    Json::obj()
                        .with("protocolVersion", Json::str(version))
                        .with(
                            "capabilities",
                            Json::obj().with("tools", Json::obj().with("listChanged", false.into())),
                        )
                        .with(
                            "serverInfo",
                            Json::obj()
                                .with("name", Json::str("looma"))
                                .with("title", Json::str("Looma"))
                                .with("version", Json::str(VERSION)),
                        )
                        .with("instructions", Json::str(INSTRUCTIONS)),
                )
            }
            "ping" => result(id, Json::obj()),
            "tools/list" => {
                result(id, Json::obj().with("tools", Json::Arr(TOOLS.iter().map(Tool::to_json).collect())))
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Json::as_str) else {
                    return Some(error(id, -32602, "tools/call needs the tool's name"));
                };
                let Some(tool) = TOOLS.iter().find(|t| t.name == name) else {
                    return Some(error(id, -32602, &format!("there is no tool '{name}'")));
                };
                let args = params.get("arguments").cloned().unwrap_or(Json::obj());
                if let Some(missing) =
                    tool.params.iter().find(|p| p.2 && args.get(p.0).is_none_or(Json::is_null))
                {
                    return Some(error(id, -32602, &format!("{name} needs the argument '{}'", missing.0)));
                }
                let (output, failed) = match self.call(name, &args) {
                    Ok(o) => (o, false),
                    Err(message) => (Output::text(message), true),
                };
                let mut content =
                    vec![Json::obj().with("type", Json::str("text")).with("text", Json::str(output.text))];
                if let Some(png) = output.png {
                    content.push(
                        Json::obj()
                            .with("type", Json::str("image"))
                            .with("data", Json::str(base64(&png)))
                            .with("mimeType", Json::str("image/png")),
                    );
                }
                let mut r = Json::obj().with("content", Json::Arr(content)).with("isError", failed.into());
                if let Some(data) = output.data.filter(|d| d.as_object().is_some()) {
                    r.set("structuredContent", data);
                }
                result(id, r)
            }
            other => error(id, -32601, &format!("method '{other}' is not supported")),
        })
    }

    fn run(&mut self, command: &str, args: &Json) -> Result<Json, String> {
        self.session.execute(command, args).map_err(|e| format!("{} ({})", e.message, e.code))
    }

    fn call(&mut self, tool: &str, args: &Json) -> Result<Output, String> {
        let text = |name: &str| args.get(name).and_then(Json::as_str);
        match tool {
            "new_project" => {
                let mut start = Json::obj();
                for key in ["name", "body"] {
                    if let Some(v) = text(key) {
                        start.set(key, Json::str(v));
                    }
                }
                // Check the block before throwing the current garment away.
                if let Some(block) = text("block") {
                    if !registry::BLOCKS.contains(&block) {
                        return Err(format!(
                            "unknown block '{block}'; the blocks are: {}",
                            registry::BLOCKS.join(", ")
                        ));
                    }
                }
                self.run("project.new", &start)?;
                self.path = None;
                if let Some(block) = text("block") {
                    self.run("block.add", &Json::obj().with("block", Json::str(block)))?;
                }
                self.run("inspect", &Json::obj()).map(Output::json)
            }
            "open_project" => {
                let path = text("path").unwrap_or("");
                let content =
                    std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
                self.session.load(&content).map_err(|e| format!("{path}: {e}"))?;
                self.path = Some(path.to_string());
                self.run("inspect", &Json::obj()).map(Output::json)
            }
            "save_project" => {
                let path = text("path")
                    .map(str::to_string)
                    .or_else(|| self.path.clone())
                    .ok_or("this garment has never been saved: give a path ending in .looma")?;
                if !has_extension(&path, "looma") {
                    return Err("a project file's name must end in .looma".to_string());
                }
                // Saved only once the file is safely written: a failed save leaves it marked unsaved.
                let content = self.session.project_text();
                write_file(&path, content.as_bytes())?;
                self.session.save();
                self.path = Some(path.clone());
                Ok(Output::text(format!("saved {path}")))
            }
            "list_commands" => {
                let group = text("group").unwrap_or("");
                let list: Vec<Json> = COMMANDS
                    .iter()
                    .filter(|c| group.is_empty() || c.id.split('.').next() == Some(group) || c.id == group)
                    .map(|c: &CommandSpec| {
                        Json::obj()
                            .with("command", Json::str(c.id))
                            .with("about", Json::str(c.about.0))
                            .with("args", c.args_schema())
                    })
                    .collect();
                if list.is_empty() {
                    return Err(format!("no command belongs to the group '{group}'"));
                }
                Ok(Output::json(Json::obj().with("commands", Json::Arr(list))))
            }
            "execute" => {
                let command = text("command").unwrap_or("");
                let command_args = args.get("args").cloned().unwrap_or(Json::obj());
                self.run(command, &command_args).map(Output::json)
            }
            "batch" => {
                let steps = args.get("steps").and_then(Json::as_array).ok_or("steps must be a list")?;
                let mut results = Vec::new();
                let mut edits = 0;
                for (i, step) in steps.iter().enumerate() {
                    let command = step.get("command").and_then(Json::as_str).unwrap_or("");
                    let step_args = step.get("args").cloned().unwrap_or(Json::obj());
                    let before = self.session.state().get("revision").and_then(Json::as_f64);
                    match self.run(command, &step_args) {
                        Ok(r) => {
                            let edit = registry::find(command)
                                .is_some_and(|c| c.effect == cc_engine::command::Effect::Edit);
                            if edit && self.session.state().get("revision").and_then(Json::as_f64) != before {
                                edits += 1;
                            }
                            results.push(r);
                        }
                        Err(message) => {
                            for _ in 0..edits {
                                let _ = self.session.execute("edit.undo", &Json::obj());
                            }
                            return Err(format!("step {} ({command}) failed: {message}. The {edits} edits before it were undone.", i + 1));
                        }
                    }
                }
                Ok(Output::json(Json::obj().with("results", Json::Arr(results))))
            }
            "inspect" | "doctor" => self.run(tool, &Json::obj()).map(Output::json),
            "drape" => {
                let r = match args.get("frames").and_then(Json::as_i64) {
                    Some(0) => self.run("sim.reset", &Json::obj())?,
                    Some(n) if (1..=6000).contains(&n) => {
                        let mut left = n;
                        let mut last = Json::obj();
                        while left > 0 {
                            let chunk = left.min(600);
                            last = self.run("sim.step", &Json::obj().with("frames", Json::int(chunk)))?;
                            left -= chunk;
                        }
                        last
                    }
                    Some(_) => return Err("frames must be between 0 and 6000".to_string()),
                    None => self.run("sim.drape", &Json::obj())?,
                };
                Ok(Output::json(r))
            }
            "snapshot" => {
                let size = |name: &str, default: i64| {
                    args.get(name).and_then(Json::as_i64).unwrap_or(default).clamp(64, 2048) as u32
                };
                let (width, height) = (size("width", 600), size("height", 800));
                let view = text("view").unwrap_or("three-quarter");
                let wireframe = args.get("wireframe").and_then(Json::as_bool).unwrap_or(false);
                if let Some(path) = text("path") {
                    if !has_extension(path, "png") {
                        return Err("a snapshot's file name must end in .png".to_string());
                    }
                }
                let png = self.session.snapshot(view, width, height, wireframe);
                let mut note = format!("{view} view, {width} x {height} pixels");
                if let Some(path) = text("path") {
                    write_file(path, &png)?;
                    note.push_str(&format!(", written to {path}"));
                }
                Ok(Output { text: note, data: None, png: Some(png) })
            }
            "export" => {
                let path = text("path").unwrap_or("");
                let avatar = args.get("avatar").and_then(Json::as_bool).unwrap_or(false);
                let extension = std::path::Path::new(path).extension().and_then(|e| e.to_str());
                let extension = extension.unwrap_or("").to_ascii_lowercase();
                let (command, command_args, _) = cc_engine::export::by_extension(&extension, avatar)
                    .ok_or_else(|| format!("the path must end in {}", cc_engine::export::EXTENSIONS))?;
                let r = self.run(command, &command_args)?;
                let content = cc_engine::export::bytes_of(&r);
                write_file(path, &content)?;
                Ok(Output::text(format!("wrote {path} ({} bytes)", content.len())))
            }
            "import_model" => {
                let path = text("path").unwrap_or("");
                let command = match text("as") {
                    Some("mannequin") => "avatar.import",
                    Some("object") => "prop.add",
                    _ => return Err("'as' must be mannequin or object".to_string()),
                };
                let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
                let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("model");
                let mut a = Json::obj()
                    .with("data", Json::str(cc_core::base64::encode(&bytes)))
                    .with("name", Json::str(name));
                for key in ["unit", "up"] {
                    if let Some(v) = text(key) {
                        a.set(key, Json::str(v));
                    }
                }
                self.run(command, &a).map(Output::json)
            }
            "search_catalog" => {
                let mut q = Json::obj();
                for key in ["query", "area"] {
                    if let Some(v) = text(key) {
                        q.set(key, Json::str(v));
                    }
                }
                if let Some(limit) = args.get("limit").and_then(Json::as_i64) {
                    q.set("limit", Json::int(limit.clamp(1, 500)));
                }
                self.run("catalog.search", &q).map(Output::json)
            }
            other => Err(format!("the tool '{other}' has no handler")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        let mut session = Session::new();
        session.body_cell = 30.0;
        Server { session, path: None }
    }

    fn call(s: &mut Server, text: &str) -> Json {
        s.handle(&Json::parse(text).unwrap()).expect("a request gets a reply")
    }

    #[test]
    fn base64_matches_the_standard_examples() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }

    #[test]
    fn handshake_and_tool_list() {
        let mut s = server();
        let r = call(
            &mut s,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        );
        assert_eq!(
            r.get("result").and_then(|r| r.get("protocolVersion")).and_then(Json::as_str),
            Some("2025-03-26")
        );
        let r = call(
            &mut s,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
        );
        assert_eq!(
            r.get("result").and_then(|r| r.get("protocolVersion")).and_then(Json::as_str),
            Some(PROTOCOL)
        );
        assert!(s
            .handle(&Json::parse(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).unwrap())
            .is_none());
        let r = call(&mut s, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
        let tools = r.get("result").and_then(|r| r.get("tools")).and_then(Json::as_array).unwrap();
        assert_eq!(tools.len(), TOOLS.len());
        for t in tools {
            assert_eq!(
                t.get("inputSchema").and_then(|s| s.get("type")).and_then(Json::as_str),
                Some("object")
            );
        }
        let r = call(&mut s, r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#);
        assert_eq!(r.get("error").and_then(|e| e.get("code")).and_then(Json::as_i64), Some(-32601));
    }

    #[test]
    fn every_listed_tool_has_a_handler() {
        for tool in TOOLS {
            let mut s = server();
            if let Err(message) = s.call(tool.name, &Json::obj()) {
                assert!(!message.contains("has no handler"), "{}", tool.name);
            }
        }
    }

    fn tool(s: &mut Server, name: &str, args: &str) -> Json {
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{{"name":"{name}","arguments":{args}}}}}"#
        );
        call(s, &request).get("result").cloned().unwrap_or_else(|| panic!("{name} gave no result"))
    }

    fn is_error(r: &Json) -> bool {
        r.get("isError").and_then(Json::as_bool).unwrap_or(false)
    }

    #[test]
    fn a_garment_is_made_checked_and_seen() {
        let mut s = server();
        let r = tool(&mut s, "new_project", r#"{"name":"Test","block":"skirt"}"#);
        assert!(!is_error(&r));
        let patterns =
            r.get("structuredContent").and_then(|c| c.get("patterns")).and_then(Json::as_array).unwrap();
        assert_eq!(patterns.len(), 2);
        let id = patterns[0].get("id").and_then(Json::as_i64).unwrap();
        let r = tool(
            &mut s,
            "execute",
            &format!(r#"{{"command":"pattern.rename","args":{{"pattern":{id},"name":"Front panel"}}}}"#),
        );
        assert!(!is_error(&r));
        assert_eq!(s.session.doc().patterns[0].name, "Front panel");
        let r = tool(&mut s, "execute", r#"{"command":"pattern.delete","args":{"pattern":4040}}"#);
        assert!(is_error(&r), "a failed command is a tool error, not a protocol error");
        let r = tool(&mut s, "snapshot", r#"{"width":64,"height":64}"#);
        let content = r.get("content").and_then(Json::as_array).unwrap();
        assert_eq!(content[1].get("mimeType").and_then(Json::as_str), Some("image/png"));
        assert!(content[1].get("data").and_then(Json::as_str).unwrap().starts_with("iVBORw0KGgo"));
        let r = tool(&mut s, "list_commands", r#"{"group":"seam"}"#);
        let commands =
            r.get("structuredContent").and_then(|c| c.get("commands")).and_then(Json::as_array).unwrap();
        let seams = cc_engine::registry::COMMANDS.iter().filter(|c| c.id.starts_with("seam.")).count();
        assert!(seams >= 3 && commands.len() == seams, "the group lists its commands and no others");
        let r = tool(&mut s, "save_project", r#"{"path":"/tmp/not-a-project.txt"}"#);
        assert!(is_error(&r), "only .looma files are written as projects");
        let reply = call(
            &mut s,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"open_project","arguments":{}}}"#,
        );
        assert_eq!(reply.get("error").and_then(|e| e.get("code")).and_then(Json::as_i64), Some(-32602));
    }

    #[test]
    fn a_failed_batch_leaves_the_garment_as_it_was() {
        let mut s = server();
        tool(&mut s, "new_project", r#"{"block":"skirt"}"#);
        let before = s.session.doc().clone();
        let r = tool(
            &mut s,
            "batch",
            r#"{"steps":[{"command":"pattern.add-rectangle","args":{"width":200,"height":200}},{"command":"fabric.add","args":{"preset":"denim"}},{"command":"seam.delete","args":{"seam":9999}}]}"#,
        );
        assert!(is_error(&r));
        assert_eq!(s.session.doc(), &before);
        let r = tool(
            &mut s,
            "batch",
            r#"{"steps":[{"command":"pattern.add-rectangle","args":{"width":200,"height":200}},{"command":"inspect"}]}"#,
        );
        assert!(!is_error(&r));
        assert_eq!(s.session.doc().patterns.len(), 3);
    }
}
