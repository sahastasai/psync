// The psync book's Worker. The book lives at psync.used.rs; the old host, psync.sahasta.com,
// redirects there permanently, keeping the path and query, so old links keep working.
const HOME = "psync.used.rs";

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.hostname !== HOME && url.hostname.endsWith(".sahasta.com")) {
      url.hostname = HOME;
      return Response.redirect(url.toString(), 301);
    }
    return env.ASSETS.fetch(request);
  },
};
