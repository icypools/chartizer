/* C ABI of the Chartizer Rust core (core/chartizer-ffi/src). Hand-written, kept in sync with every
 * `pub extern "C" fn` there: scripts/build-rust-core.sh refuses to build when a function is missing from this file
 * (cbindgen isn't required). Strings are UTF-8; every returned string is released with cz_free. Flags are int32
 * (0 / 1). Data calls block: call them off the UI thread. A chart handle is not thread-safe. */
#ifndef CHARTIZER_FFI_H
#define CHARTIZER_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CzChart CzChart; /* opaque: chartizer_core::session::Session */

void cz_free(char *p);
char *cz_version(void);

/* A chart: load, view, studies, draw list. */
CzChart *cz_chart_new(int32_t dark);
void cz_chart_free(CzChart *h);
void cz_chart_set_dark(CzChart *h, int32_t dark);
char *cz_chart_symbol(CzChart *h);
char *cz_chart_interval(CzChart *h);
char *cz_chart_load(CzChart *h, const char *symbol, const char *interval, int32_t demo);
/* Events a load left loading: wait off the chart's lock (1: some to apply), then apply under it (1: redraw). */
int32_t cz_chart_events_wait(CzChart *h);
int32_t cz_chart_events_apply(CzChart *h);
void cz_chart_set_type(CzChart *h, uint32_t index);
void cz_chart_set_studies(CzChart *h, const char *shorts);
void cz_chart_toggle_study(CzChart *h, const char *short_name, int32_t on);
void cz_chart_pan(CzChart *h, double dx);
void cz_chart_zoom(CzChart *h, double factor);
void cz_chart_reset_view(CzChart *h);
void cz_chart_hover(CzChart *h, double x, double y);
char *cz_chart_command(CzChart *h, const char *json);
double cz_grid_sync(CzChart *const *charts, size_t n, size_t active, int crosshair, int time);
char *cz_chart_render(CzChart *h, double width, double height);

/* AI control commands on a chart (h may be NULL for data commands). */
char *cz_control(CzChart *h, const char *json);

/* Stateless helpers, JSON in and out: {"fn": …}. The Swift apps' bridge uses the "swift.*" functions
 * (core/chartizer-ffi/src/swift_call.rs). */
char *cz_call(const char *json);

/* OptionMath without text in between: op 0 price, 1 greeks (out[0..5]: delta, gamma, theta, vega, rho),
 * 2 implied volatility (x = price; returns 0 when there is none), 3 ncdf(s), 4 npdf(s), 5 years(expiry s, from k),
 * 6 intrinsic value (spot s, strike k).
 * x is the volatility for ops 0 and 1. out must hold 5 doubles. Returns 1, or -1 for an unknown op. */
int32_t cz_option_math(int32_t op, int32_t call, double s, double k, double t, double r, double q, double x, double *out);

/* Direct calls for the Swift apps' hot paths (swift_fast.rs): no JSON on the way. Bars are 6 doubles each (time, open,
 * high, low, close, volume: Swift's Bar as it lies in memory); `off` is added to each time on the way in and taken off
 * on the way out (978307200 for Swift Date's seconds since 2001, 0 for seconds since 1970). Returns 1 an answer,
 * 0 none, -1 failed (the caller keeps its own path). */
typedef struct { double *ptr; size_t len; size_t cap; } CzF64s; /* Rust-owned: release with cz_f64s_free */
void cz_f64s_free(CzF64s v);
int32_t cz_heikin_ashi(const double *bars, size_t n, double off, double *out); /* out: room for n bars */
int32_t cz_clean(const double *bars, size_t n, double off, int32_t despike, int32_t snapshots, CzF64s *out);
int32_t cz_resample(const double *bars, size_t n, double off, const char *interval, const char *tz, CzF64s *out);
int32_t cz_aggregate(const double *bars, size_t n, double off, size_t size, CzF64s *out);
int32_t cz_from_samples(const double *t, const double *v, size_t n, double off, CzF64s *out);
int32_t cz_ma(const char *kind, const double *x, size_t n, size_t len, const double *volume, size_t nvol, double *out);
/* A chart's studies on one bar set in one call: specs is a JSON array of {"kind","params","color","source"?,"maType"?,
 * "vw"?,"visibleStart"?} (visibleStart: a VWAP anchored to the first bar in view). NULL when a spec can't be read. The handle owns the meta JSON, the values and the per-bar color indices. */
typedef struct CzStudies CzStudies;
CzStudies *cz_studies(const char *specs, const double *bars, size_t n, double off, int32_t intraday, int32_t utc);
const char *cz_studies_meta(const CzStudies *h);
const double *cz_studies_values(const CzStudies *h, size_t study, size_t line, size_t *len);
const uint8_t *cz_studies_colors(const CzStudies *h, size_t study, size_t line, size_t *len);
void cz_studies_free(CzStudies *h);
/* SymbolMap: op 0 yahoo, 1 display, 2 fred, 3 cnbc, 4 dvol, 5 cryptoProduct, 6 isPerp, 7 unsupported, 8 hasFinancials,
 * 9 hasExtended, 10 multiplier, 11 cap, 12 yahooContract, 13 cryptoParts (exchange, base, quote joined by U+001F). Returns 0 none, 1 a string in *str (cz_free), 2 a flag in
 * *num, 3 a number in *num, -1 failed. */
int32_t cz_symbol(int32_t op, const char *raw, double now, const char *tz, char **str, double *num);
/* Per bar and per frame. */
int32_t cz_us_session(double t); /* 0 regular, 1 pre, 2 post, 3 overnight */
int32_t cz_period_start(double t, const char *interval, int32_t utc, double *out);
int32_t cz_bucket(double t, const char *interval, const char *tz, double *out);
char *cz_elapsed(double seconds, int32_t intraday); /* cz_free */
int64_t cz_magnet_index(double f_index, int64_t count);
int32_t cz_magnet_snap(const double *prices, const double *ys, double pointer_y, double *out); /* high, low, open, close */
int32_t cz_chart_frame(const double *bars, size_t n, const double *cmp, size_t ncmp, const double *view, int32_t flags, const double *range, double *out); /* viewport.rs fit; out: start, end, last index, per bar, lo, hi, base, auto lo, auto hi */
int32_t cz_viewport(int32_t op, const double *a, size_t na, double *out); /* viewport.rs gestures and clamps, by op (swift_fast.rs) */
int32_t cz_chart_axes(const double *bars, size_t n, const double *view, int32_t flags, const double *extra, const char *tz,
                      double *ticks, size_t tick_cap, size_t *nticks, double *labels, size_t label_cap, size_t *nlabels,
                      double *cross); /* axis.rs: price and time labels, crosshair, synced bar (swift_fast.rs) */
int32_t cz_legend_values(const double *bars, size_t n, const double *view, int32_t flags, const double *hover, const double *cmp,
                         const size_t *lens, size_t ncmp, double *out); /* legend.rs: the legend's bar, change, compare values (swift_fast.rs) */
int32_t cz_drawing(int32_t op, const double *bars, size_t n, const double *a, size_t na, double *out); /* drawings.rs: time <-> index, outlines, hit tests, handle and body drags, by op (swift_fast.rs) */
int32_t cz_compare_align(const double *bars, size_t n, const double *other, size_t m, int32_t intraday, double *out); /* chart.rs align_compare (swift_fast.rs) */
int32_t cz_compare_line(const double *view, int32_t flags, const double *line, size_t n, double *out); /* chart.rs compare_base / compare_tag, one line (swift_fast.rs) */
int32_t cz_event_index(const double *bars, size_t n, const double *events, size_t k, double now, double *out, size_t *count); /* events.rs index_events (swift_fast.rs) */
/* The Mac's chart mirrored into a session and its draw list (swift_chart.rs). */
typedef struct CzDrawList CzDrawList; /* opaque: swift_chart.rs DrawList */
int32_t cz_mirror_bars(CzChart *h, const double *bars, size_t n, const char *compare);
int32_t cz_mirror_state(CzChart *h, const char *json);
int32_t cz_mirror_view(CzChart *h, const double *v, size_t n);
int32_t cz_mirror_frame(CzChart *h, double w, double ht, double *out);
/* The studies the session computed last, for a JSON array of study ids, as a cz_studies handle (null meta entries:
   none for that id). */
/* An average's values (kind 0, key: its id), a compare line (1, key: its symbol) or the event markers' (bar, event)
   pairs (2) from the session's last recompute; *len numbers, owned by the session. */
/* Moves the session's view and writes it to out[2] (bars across, bars off the right): op 0 set (a, b; NaN keeps),
   1 scroll (a dx, b dy, c precise, d plot width), 2 pinch (a magnification, d plot width), 3 drag (a points, b points
   a bar), 4 end of the pinch (a 0) or drag (a 1), 5 zoom from outside (a bars, d plot width; 0 when nothing moves). */
int32_t cz_view(CzChart *h, int32_t op, double a, double b, double c, double d, double *out);
/* Moves the session's hand-set price range and writes it to out[2] (NaN: auto): op 0 set (a, b; NaN auto), 1 price
   pinch (a magnification; b, c the range at its start), 2 drag (a points down; b, c the range at its start; d plot
   height; e 0 plot, 1 inverted plot, 2 price axis), 3 end of the pinch (a 0) or drag (a 1). */
int32_t cz_price(CzChart *h, int32_t op, double a, double b, double c, double d, double e, double *out);
/* An indicator pane gesture on pane k (top to bottom); returns its stretch or height (NaN for an end, -1 on a bad
   call): op 0 axis pinch (a magnification, b stretch at its start), 1 axis drag (a points down, b the same), 2 end of
   the stretch, 3 resize (a points taller, b height at its start), 4 end of the resize. */
double cz_pane(CzChart *h, int32_t op, size_t k, double a, double b);
CzDrawList *cz_mirror_render(CzChart *h);
const double *cz_drawlist_nums(const CzDrawList *d, size_t *n);
const uint8_t *cz_drawlist_text(const CzDrawList *d, size_t *n);
/* A window's chart from the "ops" text its core call answered, as a draw list. */
CzDrawList *cz_drawlist_from_ops(const char *ops);
void cz_drawlist_free(CzDrawList *d);
typedef void (*CzMeasure)(const uint8_t *text, size_t len, double size, int32_t weight, int32_t face, double *out);
void cz_set_text_measure(CzMeasure cb); /* how labels are measured (width, height); NULL: the core's estimate */
int32_t cz_panes(int32_t op, const double *a, size_t na, double *out, size_t nout); /* panes.rs layout and hit tests (swift_fast.rs) */
int32_t cz_pane_scale(const double *const *lines, const size_t *lens, const int32_t *flags, size_t nlines, size_t start, size_t end, const double *range, const double *levels, size_t nlevels, double stretch, const double *rect, double last, double *out); /* panes.rs scale (swift_fast.rs) */
int32_t cz_click_location(const double *xy, int32_t has_hover, double *out); /* xy: click (+ hover); out: 2 */
int32_t cz_source_values(const char *source, const double *bars, size_t n, double off, double *out);
int32_t cz_ma_values(const char *kind, const char *source, int64_t len, int64_t offset, const double *bars, size_t n, double off, double *out);
/* Chart event bubbles: items n x 7 (x, kind 0 earnings/1 dividend/2 next earnings, has value, value, has estimate, estimate,
 * time), quarters m x 6 (end, is estimate, has eps, eps, has consensus, consensus); out n x 3 (index, y, tone), drawing order. */
int32_t cz_marker_layout(const double *items, size_t n, const double *quarters, size_t m, double plot_max_y, double r, double *out);
int64_t cz_marker_hit(const double *xy, size_t n, double x, double y, double reach); /* index or -1 */
/* The payoff chart, per frame: its P&L range (has_view: pnl_lo / pnl_hi as they are) into out[2]; its round ticks,
 * one per line ("<value bits in hex>\t<label>", P&L ticks, a line "|", price ticks); the hover readout at a fraction
 * of the width (prices, at_expiry, at_date: n points each). Strings freed with cz_free. */
void cz_payoff_range(const double *at_expiry, size_t n_exp, const double *at_date, size_t n_date, int32_t has_view, double pnl_lo, double pnl_hi, double *out);
char *cz_payoff_ticks(double lo, double hi, double x0, double x1);
char *cz_payoff_readout(const double *prices, const double *at_expiry, const double *at_date, size_t n, double fraction);
/* One net volume line's values on n bars into out[n], neg[i] = 1 where below zero. source: 0 the series (keys as
 * 1970 times, vals, m of them, any order), 1 the chart's own dollar volume, 2 that per bucketed time (first bar's). */
/* A Yahoo chart response: 1 bars in *out and the currency (or NULL) in *msg, 0 Yahoo's error in *msg, -1 failed. */
int32_t cz_yahoo_bars(const uint8_t *body, size_t len, const char *symbol, int32_t fx_fix, double off, CzF64s *out, char **msg);
/* cz_call's "swift.*" functions alone (the apps link only these, not the rest of cz_call). */
char *cz_swift_call(const char *json);
/* The shell's HTTP sender for the brokers' requests (swift_broker.rs): takes a request as JSON, answers
   {"status","body"} or {"error"} in a string from malloc (the core frees it). NULL forgets it. */
typedef char *(*CzHttpCallback)(const char *request);
void cz_broker_set_http(CzHttpCallback cb);
/* chartizer-data's HTTP through the app: the handler performs the request (JSON: method, url, headers, body (base64),
   timeout) and calls cz_http_reply with the slot before it returns; status < 0 for an error (its text in error). */
typedef void (*CzHttp)(void *slot, const char *request);
void cz_set_http(CzHttp handler);
/* The live trades' websockets, carried by the app: op 0 open text (a URL) as socket id, 1 send text, 2 ping, 3 close.
   It answers with cz_socket_event: kind 0 a message, 1 a pong, 2 the socket failed. */
typedef void (*CzSocket)(const char *venue, int32_t op, uint64_t id, const char *text);
void cz_set_sockets(CzSocket handler);
void cz_socket_event(const char *venue, uint64_t id, int32_t kind, const char *text);
void cz_http_reply(void *slot, int32_t status, const uint8_t *body, size_t len, const char *error);

char *cz_search(const char *query, const char *watchlist, int32_t online);
char *cz_catalog(void);
char *cz_quotes(const char *symbols);
char *cz_display(const char *symbol);
char *cz_format_price(double v);
char *cz_watchlists(const char *json, const char *seed);
char *cz_watchlist_apply(const char *json, const char *op);
char *cz_uuid(const char *seed);

#ifdef __cplusplus
}
#endif

#endif /* CHARTIZER_FFI_H */
