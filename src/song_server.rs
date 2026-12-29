//! Serves your songs to the page's <audio> player at /songs/<id>, straight
//! from where they sit on the phone. Answers "Range" requests (the player
//! asks for pieces when you seek), so it never loads a whole song at once.
//!
//! The work happens on a thread; the page gets each piece when it's read.

// Your Dioxus is set up for phones (the "mobile" feature), which also covers
// running it on your Mac. If you ever build with the "desktop" feature
// instead, change `mobile` to `desktop` here.
use dioxus::mobile as host;

/// Call once in a component that's on screen while music plays (Musicpage).
pub fn use_song_server() {
    host::use_asset_handler("songs", |request, responder| {
        let range = request
            .headers()
            .get("range")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let path = request.uri().path().to_string();
        std::thread::spawn(move || {
            let (status, headers, body) = crate::songs::serve_song(&path, range.as_deref());
            let mut response = host::wry::http::Response::builder().status(status);
            for (name, value) in headers {
                response = response.header(name, value);
            }
            match response.body(body) {
                Ok(r) => responder.respond(r),
                Err(e) => eprintln!("songs: {e}"),
            }
        });
    });
}