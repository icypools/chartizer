// The mouse of scripts/mac-gestures.py, loaded into a test copy of the Mac app (DYLD_INSERT_LIBRARIES), so that nothing of
// it is in the app itself. It does each line added to the file $CHARTIZER_MOUSE once, in points from the window's bottom left:
//   move x y | scroll x y dx dy steps | drag x y x2 y2 | click x y | double x y |
//   key code character mods (of NSEvent, as numbers)
// A window nobody can see is not drawn, so the copy's stands at the screen's right edge with three points of it in view.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

static NSWindow *window(void) {
    NSWindow *best = nil;
    for (NSWindow *w in NSApp.windows) if (w.isVisible && w.frame.size.width > MAX(300, best.frame.size.width)) best = w;
    return best;
}
static void after(int step, dispatch_block_t f) { dispatch_after(dispatch_time(DISPATCH_TIME_NOW, step * 16 * NSEC_PER_MSEC), dispatch_get_main_queue(), f); }

static void nothing(id self, SEL _cmd) {}
static BOOL yes(id self, SEL _cmd, id e) { return YES; }
static BOOL isKey(NSWindow *self, SEL _cmd) { return self == window(); }
static NSWindow *theKeyWindow(id self, SEL _cmd) { return window(); }
static void put(Class c, SEL s, IMP f) { method_setImplementation(class_getInstanceMethod(c, s), f); }

static void mouse(NSEventType t, double x, double y, int clicks) {
    static int number = 100;
    if (t == NSEventTypeLeftMouseDown) number++;
    // A click in a window behind others counts at once.
    for (NSView *v = [window().contentView.superview hitTest:NSMakePoint(x, y)]; v; v = v.superview) class_replaceMethod(v.class, @selector(acceptsFirstMouse:), (IMP)yes, "B@:@");
    [NSApp sendEvent:[NSEvent mouseEventWithType:t location:NSMakePoint(x, y) modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window().windowNumber
                                         context:nil eventNumber:number clickCount:clicks pressure:t == NSEventTypeLeftMouseUp ? 0 : 1]];
}
/// The views that follow the mouse at a point are told as AppKit tells them: it came in, it moved.
static void hover(NSView *v, double x, double y) {
    NSEvent *e = [NSEvent mouseEventWithType:NSEventTypeMouseMoved location:NSMakePoint(x, y) modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
                                windowNumber:window().windowNumber context:nil eventNumber:0 clickCount:0 pressure:0];
    for (NSTrackingArea *a in v.trackingAreas) {
        NSRect r = a.options & NSTrackingInVisibleRect ? v.visibleRect : a.rect;
        if (!NSPointInRect([v convertPoint:NSMakePoint(x, y) fromView:nil], r)) continue;
        if (a.options & NSTrackingMouseEnteredAndExited && [a.owner respondsToSelector:@selector(mouseEntered:)])
            [(NSResponder *)a.owner mouseEntered:[NSEvent enterExitEventWithType:NSEventTypeMouseEntered location:NSMakePoint(x, y) modifierFlags:0 timestamp:e.timestamp
                                                                    windowNumber:e.windowNumber context:nil eventNumber:0 trackingNumber:(NSInteger)a userData:NULL]];
        if (a.options & NSTrackingMouseMoved && [a.owner respondsToSelector:@selector(mouseMoved:)]) [(NSResponder *)a.owner mouseMoved:e];
    }
    for (NSView *s in v.subviews) hover(s, x, y);
}
static void scroll(double x, double y, int dx, int dy) {
    CGEventRef c = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 2, dy, dx);
    NSPoint p = [window() convertPointToScreen:NSMakePoint(x, y)];
    CGEventSetLocation(c, CGPointMake(p.x, NSScreen.screens[0].frame.size.height - p.y));
    for (int f = 91; f <= 92; f++) CGEventSetIntegerValueField(c, f, window().windowNumber);
    CGEventSetIntegerValueField(c, 51, window().windowNumber);
    [NSApp sendEvent:[NSEvent eventWithCGEvent:c]];
    CFRelease(c);
}

static void key(NSEventType t, int code, int c, NSEventModifierFlags mods) {
    NSString *s = [NSString stringWithFormat:@"%C", (unichar)c];
    // (The menu of an app behind others isn't kept: it is asked anew, as when it opens.)
    if (mods & NSEventModifierFlagCommand) for (NSMenuItem *m in NSApp.mainMenu.itemArray) {
        if ([m.submenu.delegate respondsToSelector:@selector(menuNeedsUpdate:)]) [m.submenu.delegate menuNeedsUpdate:m.submenu];
        if ([m.submenu.delegate respondsToSelector:@selector(menuWillOpen:)]) [m.submenu.delegate menuWillOpen:m.submenu];
        [m.submenu update];
    }
    [NSApp sendEvent:[NSEvent keyEventWithType:t location:NSZeroPoint modifierFlags:mods timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window().windowNumber
                                       context:nil characters:s charactersIgnoringModifiers:s isARepeat:NO keyCode:code]];
}

static void run(NSArray<NSString *> *l) {
    NSString *what = l[0];
    if ([what isEqual:@"key"]) {
        key(NSEventTypeKeyDown, [l[1] intValue], [l[2] intValue], [l[3] integerValue]);
        return after(3, ^{ key(NSEventTypeKeyUp, [l[1] intValue], [l[2] intValue], [l[3] integerValue]); });
    }
    double x = [l[1] doubleValue], y = [l[2] doubleValue], a = l.count > 4 ? [l[3] doubleValue] : 0, b = l.count > 4 ? [l[4] doubleValue] : 0;
    if ([what isEqual:@"move"]) for (int i = 0; i <= 10; i++) after(i, ^{ hover(window().contentView.superview, x - 10 + i, y); });
    if ([what isEqual:@"scroll"]) for (int i = 0; i < [l[5] intValue]; i++) after(i, ^{ scroll(x, y, a, b); });
    if ([what isEqual:@"drag"]) {
        mouse(NSEventTypeLeftMouseDown, x, y, 1);
        for (int i = 1; i <= 20; i++) after(i, ^{ mouse(NSEventTypeLeftMouseDragged, x + (a - x) * i / 20, y + (b - y) * i / 20, 1); });
        after(21, ^{ mouse(NSEventTypeLeftMouseUp, a, b, 1); });
    }
    if ([what isEqual:@"click"] || [what isEqual:@"double"]) for (int k = 1; k <= ([what isEqual:@"double"] ? 2 : 1); k++) {
        after(k * 8, ^{ mouse(NSEventTypeLeftMouseDown, x, y, k); });
        after(k * 8 + 2, ^{ mouse(NSEventTypeLeftMouseUp, x, y, k); });
    }
}

__attribute__((constructor)) static void start(void) {
    const char *path = getenv("CHARTIZER_MOUSE");
    if (!path) return;
    NSString *file = @(path);
    __block NSUInteger done = 0;
    // A hidden copy keeps its windows below the desktop picture.
    put(NSWindow.class, @selector(setLevel:), (IMP)nothing);
    put(NSWindow.class, @selector(orderBack:), (IMP)nothing);
    // The keys go to the key window, which an app behind others has none of.
    put(NSWindow.class, @selector(isKeyWindow), (IMP)isKey);
    put(NSApplication.class, @selector(keyWindow), (IMP)theKeyWindow);
    dispatch_async(dispatch_get_main_queue(), ^{ [NSTimer scheduledTimerWithTimeInterval:.05 repeats:YES block:^(NSTimer *t) {
        if (NSApp.isHidden) [NSApp unhideWithoutActivation];
        NSWindow *w = window();
        NSRect s = NSScreen.screens[0].frame;
        if (w && fabs(w.frame.origin.x - NSMaxX(s) + 3) > 1) {
            [w setFrameOrigin:NSMakePoint(NSMaxX(s) - 3, NSMidY(s) - w.frame.size.height / 2)];
            [w orderFrontRegardless];
            w.ignoresMouseEvents = NO;
        }
        NSArray *lines = [[NSString stringWithContentsOfFile:file encoding:NSUTF8StringEncoding error:nil] componentsSeparatedByString:@"\n"];
        while (w && done + 1 < lines.count) run([lines[done++] componentsSeparatedByString:@" "]);
    }]; });
}
