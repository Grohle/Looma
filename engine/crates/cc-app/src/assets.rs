//! The interface, as the build script embedded it: a table of `(url path, content type, bytes)`.

include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

/// The embedded file served at `path`, with its content type.
pub fn find(path: &str) -> Option<(&'static str, &'static [u8])> {
    FILES.iter().find(|(url, _, _)| *url == path).map(|(_, content_type, bytes)| (*content_type, *bytes))
}

/// How long a browser may keep a file. Files under `/assets/` carry a hash of their content in
/// their name, so they never change; everything else (the page, the engine) is asked for again
/// each time, which costs nothing on the same machine.
pub fn cache_control(path: &str) -> &'static str {
    if path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_type::content_type;

    #[test]
    fn the_page_is_embedded() {
        let (kind, bytes) =
            find("/index.html").expect("index.html is always there, if only as a placeholder");
        assert_eq!(kind, "text/html; charset=utf-8");
        assert!(!bytes.is_empty());
        if PLACEHOLDER {
            assert_eq!(FILES.len(), 1);
            assert!(std::str::from_utf8(bytes).unwrap().contains("The interface was not built"));
        }
    }

    #[test]
    fn every_embedded_file_has_a_plain_path_and_its_type() {
        for (url, kind, _) in FILES {
            assert!(url.starts_with('/') && !url.contains("//") && !url.contains('\\'), "{url}");
            assert!(!url.split('/').any(|step| step == "." || step == ".."), "{url}");
            assert_eq!(*kind, content_type(url), "{url}");
        }
        assert_eq!(find("/"), None, "the server maps '/' to the page; the table does not");
        assert_eq!(find("/index.htm"), None);
        assert_eq!(find("index.html"), None);
        assert_eq!(find("/INDEX.HTML"), None);
    }

    #[test]
    fn content_types_follow_the_extension() {
        assert_eq!(content_type("/index.html"), "text/html; charset=utf-8");
        assert_eq!(content_type("/assets/index-C0ffee12.js"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("/assets/worker-1a2b.mjs"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("/assets/index-C0ffee12.css"), "text/css; charset=utf-8");
        assert_eq!(content_type("/engine/looma.wasm"), "application/wasm");
        assert_eq!(content_type("/assets/logo.svg"), "image/svg+xml");
        assert_eq!(content_type("/assets/icon.PNG"), "image/png");
        assert_eq!(content_type("/assets/font.woff2"), "font/woff2");
        assert_eq!(content_type("/assets/index.js.map"), "application/json; charset=utf-8");
        assert_eq!(content_type("/manifest.webmanifest"), "application/manifest+json; charset=utf-8");
        // The extension is the end of the file name, not any dot of the path.
        assert_eq!(content_type("/v1.2/readme"), "application/octet-stream");
        assert_eq!(content_type("/assets/app.js.bak"), "application/octet-stream");
        assert_eq!(content_type("/noextension"), "application/octet-stream");
        assert_eq!(content_type(""), "application/octet-stream");
    }

    #[test]
    fn only_hashed_files_are_cached_for_good() {
        assert_eq!(cache_control("/index.html"), "no-cache");
        assert_eq!(cache_control("/engine/looma.wasm"), "no-cache");
        assert_eq!(cache_control("/assets/index-C0ffee12.js"), "public, max-age=31536000, immutable");
        assert_eq!(cache_control("/assetsx/a.js"), "no-cache");
    }
}
