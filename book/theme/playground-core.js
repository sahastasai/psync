// The playground's glue to psync_play.wasm (crate psync-play): no bindings generator, just its
// four exported functions. Shared by the book page (playground.js) and the test
// (scripts/playground-check.mjs).
"use strict";

/** Instantiate psync_play.wasm from its bytes; returns `run(source) -> output object`. */
async function psyncPlayground(bytes) {
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const w = instance.exports;
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  return function run(source) {
    const input = encoder.encode(source);
    const at = w.play_alloc(input.length);
    new Uint8Array(w.memory.buffer, at, input.length).set(input);
    const out = w.play(at, input.length);
    const len = w.play_len();
    // Copy before freeing: `memory.buffer` may be replaced when memory grows.
    const json = decoder.decode(new Uint8Array(w.memory.buffer, out, len).slice());
    w.play_free(at, input.length);
    w.play_free(out, len);
    return JSON.parse(json);
  };
}

/** The page's examples, with the timings psync gives them (checked by playground-check.mjs). */
const PSYNC_PLAY_EXAMPLES = [
  {
    "title": "profile_page: independent reads",
    "source": "#[psync::graph(effects(read(user, posts, avatar, friends)))]\nasync fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> {\n    let user = api.user(user_id).await?; // 40 ms\n    let posts = api.posts(user_id).await?; // 120 ms\n    let avatar = api.avatar(&user.avatar_url).await?; // 60 ms\n    let friends = api.friends(user_id).await?; // 80 ms\n    Ok(Page { user, posts, avatar, friends })\n}\n",
    "sequential_ms": 300,
    "predicted_ms": 120
  },
  {
    "title": "friend_names: a prefetched loop",
    "source": "#[psync::graph(effects(read(user, friends)))]\nasync fn friend_names(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {\n    let friends = api.friends(user_id).await?; // 80 ms\n    let mut names = Vec::new();\n    for id in friends { // 5 items\n        let friend = api.user(id).await?; // 40 ms\n        names.push(friend.name);\n    }\n    Ok(names)\n}\n",
    "sequential_ms": 280,
    "predicted_ms": 120
  },
  {
    "title": "visit: an unclassified call keeps order",
    "source": "#[psync::graph(effects(read(user, posts)))]\nasync fn visit(api: &Api, log: &Log, user_id: u64) -> Result<Vec<String>, Error> {\n    let user = api.user(user_id).await?; // 40 ms\n    log.record_visit(&user).await?; // 30 ms\n    let posts = api.posts(user_id).await?; // 120 ms\n    Ok(posts)\n}\n",
    "sequential_ms": 190,
    "predicted_ms": 190
  },
  {
    "title": "header: a chain beside a guarded call",
    "source": "#[psync::graph(effects(read(user, posts, avatar)))]\nasync fn header(api: &Api, user_id: u64, signed_in: bool) -> Result<Header, Error> {\n    let user = api.user(user_id).await?; // 40 ms\n    let avatar = api.avatar(&user.avatar_url).await?; // 60 ms\n    let posts = if signed_in {\n        api.posts(user_id).await? // 120 ms\n    } else {\n        Vec::new()\n    };\n    Ok(Header { user, avatar, posts })\n}\n",
    "sequential_ms": 220,
    "predicted_ms": 120
  }
];

if (typeof module !== "undefined") module.exports = { psyncPlayground, PSYNC_PLAY_EXAMPLES };
