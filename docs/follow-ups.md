# Technical follow-ups

Open technical work. A feature missing on a platform goes under "Open items" in [parity.md](parity.md) instead. An entry
goes away with the change that settles it.

- **Logos:** the transport doesn't hand response headers back, so logos send If-Modified-Since with the last check's time
  instead of the server's ETag or Last-Modified (a changed image is still caught by the hash).
- **Sync:** with a paid Apple Developer account it could move to CloudKit between Apple devices: no folder to pick on the
  iPhone, and push updates instead of polling.
