# Technical follow-ups

Open technical work. A feature missing on a platform goes under "Open items" in [parity.md](parity.md) instead. An entry
goes away with the change that settles it.

- **AI control:** the core's argument messages for window commands differ from the Mac's, which checks the window first
  ("No window 0; there are 1").
- **Speed:** Linux and Windows poll some state every 2 to 5 seconds; Windows and Android read each drawn frame as JSON.
- **Logos:** the transport doesn't hand response headers back, so logos send If-Modified-Since with the last check's time
  instead of the server's ETag or Last-Modified (a changed image is still caught by the hash).
- **Sync:** with a paid Apple Developer account it could move to CloudKit between Apple devices: no folder to pick on the
  iPhone, and push updates instead of polling.
- **Front month:** `expired` (futures.rs) is a calendar rule for when Yahoo's front month (=F) rolls, and Yahoo doesn't
  follow one: on 2026-12-20, 23 of 32 roots matched (`front_month_is_yahoos_live`). On the days they differ, N! and the
  curve start one contract off. The fix is to ask the feed which contract =F is.
