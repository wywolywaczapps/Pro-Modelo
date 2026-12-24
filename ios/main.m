// Thin shell around the Rust side (src/mobile.rs): screen, touches, keyboard and file pickers.
#define GLES_SILENCE_DEPRECATION
#import <AVFoundation/AVFoundation.h>
#import <GLKit/GLKit.h>
#import <MetricKit/MetricKit.h>
#import <PhotosUI/PhotosUI.h>
#import <OpenGLES/ES3/gl.h>
#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

// What the build test reads. Silent on real devices.
#if TARGET_OS_SIMULATOR
#import <notify.h>
#import <stdio.h>
static void note(NSString *s) {
    static FILE *f; static double t0;
    if (!f) { f = fopen([NSTemporaryDirectory() stringByAppendingPathComponent:@"notes.txt"].UTF8String, "a"); t0 = CACurrentMediaTime(); }
    if (f) { fprintf(f, "%8.2f %s\n", CACurrentMediaTime() - t0, s.UTF8String); fflush(f); }
}
#define NOTE(...) note([NSString stringWithFormat:__VA_ARGS__])
#else
#define NOTE(...)
#endif

void real_init(const char *settings, const char *projects, const char *scratch);
void real_start(void);
void real_resize(float w, float h, float scale, float left, float top, float right, float bottom);
void real_touch(int phase, uint64_t id, float x, float y);
void real_text(const char *s);
void real_key(int k);
void real_picked(const char *kind, const char *path);
void real_pause(void);
bool real_work(void);
int real_frame(void);
bool real_ask(char *buf, size_t len);
void real_report(const char *s);

@interface Screen : GLKView <UIKeyInput>
@property(nonatomic) BOOL typing, dirty;
@property(nonatomic) CGFloat keyboard;
@end
@implementation Screen
- (UITextAutocorrectionType)autocorrectionType { return UITextAutocorrectionTypeNo; }
- (UITextAutocapitalizationType)autocapitalizationType { return UITextAutocapitalizationTypeNone; }
- (UITextSpellCheckingType)spellCheckingType { return UITextSpellCheckingTypeNo; }
- (UITextSmartQuotesType)smartQuotesType { return UITextSmartQuotesTypeNo; }
- (UITextSmartDashesType)smartDashesType { return UITextSmartDashesTypeNo; }
- (UIKeyboardAppearance)keyboardAppearance { return UIKeyboardAppearanceDark; }
- (UIReturnKeyType)returnKeyType { return UIReturnKeyDone; }
- (BOOL)canBecomeFirstResponder { return self.typing; }
- (BOOL)hasText { return YES; }
- (void)insertText:(NSString *)s { if ([s isEqualToString:@"\n"]) real_key(1); else real_text(s.UTF8String); self.dirty = YES; }
- (void)deleteBackward { real_key(0); self.dirty = YES; }
- (void)send:(NSSet<UITouch *> *)l phase:(int)p {
    CGFloat s = self.contentScaleFactor;
    for (UITouch *t in l) { CGPoint q = [t locationInView:self]; real_touch(p, (uint64_t)(uintptr_t)t, q.x * s, q.y * s); }
    self.dirty = YES;
}
- (void)touchesBegan:(NSSet *)l withEvent:(UIEvent *)e { [self send:l phase:0]; }
- (void)touchesMoved:(NSSet *)l withEvent:(UIEvent *)e { [self send:l phase:1]; }
- (void)touchesEnded:(NSSet *)l withEvent:(UIEvent *)e { [self send:l phase:2]; }
- (void)touchesCancelled:(NSSet *)l withEvent:(UIEvent *)e { [self send:l phase:3]; }
@end

@interface Main : UIViewController <GLKViewDelegate, UIDocumentPickerDelegate, PHPickerViewControllerDelegate>
@property(nonatomic, strong) Screen *screen;
@property(nonatomic, strong) CADisplayLink *link;
@property(nonatomic) CFTimeInterval next;
@property(nonatomic, copy) NSString *kind;
@property(nonatomic) BOOL stay;
@property(nonatomic, strong) NSTimer *work;
@property(nonatomic, strong) AVAudioPlayer *hush;
@property(nonatomic) UIBackgroundTaskIdentifier grace;
@end
@implementation Main
- (void)loadView {
    EAGLContext *c = [[EAGLContext alloc] initWithAPI:kEAGLRenderingAPIOpenGLES3];
    self.screen = [[Screen alloc] initWithFrame:UIScreen.mainScreen.bounds context:c];
    self.screen.multipleTouchEnabled = YES;
    self.screen.delegate = self;
    self.screen.enableSetNeedsDisplay = NO;
    self.screen.backgroundColor = UIColor.blackColor;
    self.view = self.screen;
    [EAGLContext setCurrentContext:c];
    [self.screen bindDrawable];
    real_start();
}
- (void)viewDidLoad {
    [super viewDidLoad];
    self.link = [CADisplayLink displayLinkWithTarget:self selector:@selector(tick)];
    [self.link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    NSNotificationCenter *n = NSNotificationCenter.defaultCenter;
    [n addObserver:self selector:@selector(keyboard:) name:UIKeyboardWillChangeFrameNotification object:nil];
    // Drawing in the background ends the app, so stop before it leaves the screen.
    [n addObserver:self selector:@selector(leave) name:UIApplicationWillResignActiveNotification object:nil];
    [n addObserver:self selector:@selector(gone) name:UIApplicationDidEnterBackgroundNotification object:nil];
    [n addObserver:self selector:@selector(back) name:UIApplicationDidBecomeActiveNotification object:nil];
    [n addObserver:self selector:@selector(cut:) name:AVAudioSessionInterruptionNotification object:nil];
}
- (void)leave { NOTE(@"leave"); self.link.paused = YES; [EAGLContext setCurrentContext:self.screen.context]; real_pause(); glFinish(); if (self.stay) [self awake]; }
// Off the screen now. The last moment drawing is allowed, so give the picture's memory back and finish.
- (void)gone { NOTE(@"gone"); [EAGLContext setCurrentContext:self.screen.context]; [self.screen deleteDrawable]; glFinish(); }
- (void)ungrace { if (self.grace == UIBackgroundTaskInvalid) return; UIBackgroundTaskIdentifier g = self.grace; self.grace = UIBackgroundTaskInvalid; [UIApplication.sharedApplication endBackgroundTask:g]; }
// An app off the screen is put to sleep unless it plays something, so play silence while an AI may be building.
- (void)awake {
    if (self.work) return;
    // Half a minute that is ours whatever the sound does.
    self.grace = [UIApplication.sharedApplication beginBackgroundTaskWithName:@"build" expirationHandler:^{ [self ungrace]; }];
    if (!self.hush) {
        NSMutableData *d = [NSMutableData data];
        uint32_t n = 16000, h[] = { 0x46464952, 36 + n, 0x45564157, 0x20746d66, 16, 0x00010001, 8000, 16000, 0x00100002, 0x61746164, n };
        [d appendBytes:h length:sizeof h];
        [d increaseLengthBy:n];
        self.hush = [[AVAudioPlayer alloc] initWithData:d error:nil];
        self.hush.numberOfLoops = -1;
    }
    AVAudioSession *s = AVAudioSession.sharedInstance;
    [s setCategory:AVAudioSessionCategoryPlayback withOptions:AVAudioSessionCategoryOptionMixWithOthers error:nil];
    [s setActive:YES error:nil];
    BOOL ok = [self.hush play];
    NOTE(@"awake %d", ok); (void)ok;
    self.work = [NSTimer timerWithTimeInterval:0.25 target:self selector:@selector(working) userInfo:nil repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:self.work forMode:NSRunLoopCommonModes];
}
- (void)working {
    // Another app's sound may have stopped ours, and without it the system puts the app to sleep.
    if (!self.hush.playing) { [AVAudioSession.sharedInstance setActive:YES error:nil]; [self.hush play]; }
    if (!real_work()) [self rest];
}
- (void)rest {
    if (!self.work) return;
    [self.work invalidate];
    self.work = nil;
    [self ungrace];
    [self.hush pause];
    [AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryAmbient error:nil];
    [AVAudioSession.sharedInstance setActive:YES error:nil];
}
// A call or an alarm stops the silence.
- (void)cut:(NSNotification *)n { if (self.work && [n.userInfo[AVAudioSessionInterruptionTypeKey] unsignedIntegerValue] == AVAudioSessionInterruptionTypeEnded) { [AVAudioSession.sharedInstance setActive:YES error:nil]; [self.hush play]; } }
- (void)back {
    NOTE(@"back, state %ld", (long)UIApplication.sharedApplication.applicationState);
    if (UIApplication.sharedApplication.applicationState == UIApplicationStateBackground) return;
    [self rest];
    // The system may have taken the picture's memory while the app was away, so ask for it anew.
    [EAGLContext setCurrentContext:self.screen.context];
    [self.screen deleteDrawable];
    if (!self.screen.isFirstResponder) self.screen.keyboard = 0;
    self.link.paused = NO;
    [self size];
}
- (void)viewDidAppear:(BOOL)a { [super viewDidAppear:a]; [self back]; }
- (void)keyboard:(NSNotification *)n {
    CGRect k = [n.userInfo[UIKeyboardFrameEndUserInfoKey] CGRectValue];
    NOTE(@"keyboard %@ typing %d", NSStringFromCGRect(k), self.screen.isFirstResponder);
    // Leaving the app or closing a file picker reports an empty keyboard at the top left. Taken at its word, that
    // covers the whole screen. Pickers also report keyboards of their own.
    BOOL ours = self.screen.isFirstResponder && self.view.window && !CGRectIsEmpty(k);
    k = ours ? CGRectIntersection(self.view.bounds, [self.view convertRect:k fromView:nil]) : CGRectNull;
    self.screen.keyboard = CGRectIsEmpty(k) ? 0 : CGRectGetMaxY(self.view.bounds) - CGRectGetMinY(k);
    [self size];
}
- (void)viewDidLayoutSubviews { [super viewDidLayoutSubviews]; [self size]; }
- (void)viewSafeAreaInsetsDidChange { [super viewSafeAreaInsetsDidChange]; [self size]; }
- (void)size {
    CGFloat s = self.screen.contentScaleFactor;
    CGSize z = self.view.bounds.size;
    UIEdgeInsets e = self.view.safeAreaInsets;
    NOTE(@"size %@ insets %@ keyboard %g", NSStringFromCGSize(z), NSStringFromUIEdgeInsets(e), self.screen.keyboard);
    if (z.width < 50 || z.height < 50) return;
    real_resize(z.width * s, z.height * s, s, e.left * s, e.top * s, e.right * s, MAX(e.bottom, self.screen.keyboard) * s);
    self.screen.dirty = YES;
}
- (void)tick { if (!self.view.window || UIApplication.sharedApplication.applicationState == UIApplicationStateBackground) return; if (self.screen.dirty || CACurrentMediaTime() >= self.next) { self.screen.dirty = NO; [self.screen display]; } }
- (void)glkView:(GLKView *)v drawInRect:(CGRect)r {
#if TARGET_OS_SIMULATOR
    double was = CACurrentMediaTime();
#endif
    int f = real_frame();
#if TARGET_OS_SIMULATOR
    static int seen; static double last; double now = CACurrentMediaTime();
    if (now - was > 0.5 || now - last > 5 || seen++ < 3) { NOTE(@"frame %d took %.2f", seen, now - was); last = now; }
#endif
    self.next = CACurrentMediaTime() + (f & 1023) / 1000.0;
    self.stay = (f & 2048) != 0;
    BOOL want = (f & 1024) != 0;
    if (want != self.screen.typing) {
        self.screen.typing = want;
        dispatch_async(dispatch_get_main_queue(), ^{ if (want) [self.screen becomeFirstResponder]; else [self.screen resignFirstResponder]; });
    }
    static char buf[65536];
    while (real_ask(buf, sizeof buf)) { NSString *q = [NSString stringWithUTF8String:buf]; if (q) dispatch_async(dispatch_get_main_queue(), ^{ [self ask:q]; }); }
}
// Pictures and videos to work from come from Photos, already turned into formats Real reads.
- (void)picker:(PHPickerViewController *)p didFinishPicking:(NSArray<PHPickerResult *> *)l {
    [p dismissViewControllerAnimated:YES completion:nil];
    for (PHPickerResult *r in l) {
        NSItemProvider *i = r.itemProvider;
        BOOL film = [i hasItemConformingToTypeIdentifier:UTTypeMovie.identifier];
        NSString *type = (film ? UTTypeMovie : UTTypeImage).identifier, *name = i.suggestedName ?: (film ? @"Video" : @"Picture");
        [i loadFileRepresentationForTypeIdentifier:type completionHandler:^(NSURL *u, NSError *e) {
            // The file is gone once this returns, so copy it now.
            NSString *end = film ? (u.pathExtension.length ? u.pathExtension : @"mov") : @"jpg";
            NSString *dir = [NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString], *to = [dir stringByAppendingPathComponent:[[name stringByReplacingOccurrencesOfString:@"/" withString:@"_"] stringByAppendingPathExtension:end]];
            [NSFileManager.defaultManager createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:nil];
            BOOL ok = u && (film ? [NSFileManager.defaultManager copyItemAtPath:u.path toPath:to error:nil] : [UIImageJPEGRepresentation([self upright:[UIImage imageWithContentsOfFile:u.path]], 0.9) writeToFile:to atomically:YES]);
            dispatch_async(dispatch_get_main_queue(), ^{ if (ok) real_picked("reference", to.UTF8String); self.screen.dirty = YES; });
        }];
    }
}
/// The picture as it is seen, without a turn left to apply, and no bigger than needed.
- (UIImage *)upright:(UIImage *)i {
    if (!i) return nil;
    CGFloat k = MIN(1, 1600 / MAX(MAX(i.size.width, i.size.height), 1));
    UIGraphicsImageRendererFormat *f = [UIGraphicsImageRendererFormat preferredFormat]; f.scale = 1; f.opaque = YES;
    CGSize z = CGSizeMake(MAX(1, round(i.size.width * k)), MAX(1, round(i.size.height * k)));
    return [[[UIGraphicsImageRenderer alloc] initWithSize:z format:f] imageWithActions:^(UIGraphicsImageRendererContext *c) { [i drawInRect:CGRectMake(0, 0, z.width, z.height)]; }];
}
- (void)ask:(NSString *)q {
    NSRange c = [q rangeOfString:@":"];
    NSString *what = c.length ? [q substringToIndex:c.location] : q, *v = c.length ? [q substringFromIndex:c.location + 1] : @"";
    if ([what isEqualToString:@"copy"]) UIPasteboard.generalPasteboard.string = v;
    else if ([what isEqualToString:@"url"]) { NSURL *u = [NSURL URLWithString:v]; if (u) [UIApplication.sharedApplication openURL:u options:@{} completionHandler:nil]; }
    else if ([what isEqualToString:@"reference"]) {
        PHPickerConfiguration *g = [PHPickerConfiguration new];
        g.selectionLimit = 6;
        g.filter = [PHPickerFilter anyFilterMatchingSubfilters:@[PHPickerFilter.imagesFilter, PHPickerFilter.videosFilter]];
        g.preferredAssetRepresentationMode = PHPickerConfigurationAssetRepresentationModeCompatible;
        PHPickerViewController *p = [[PHPickerViewController alloc] initWithConfiguration:g];
        p.delegate = self;
        [self presentViewController:p animated:YES completion:nil];
    }
    else if ([@[@"open", @"import", @"image", @"song", @"give"] containsObject:what]) {
        self.kind = what;
        UIDocumentPickerViewController *p = [what isEqualToString:@"give"]
            ? [[UIDocumentPickerViewController alloc] initForExportingURLs:@[[NSURL fileURLWithPath:v]] asCopy:YES]
            : [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:@[[what isEqualToString:@"image"] ? UTTypeImage : [what isEqualToString:@"song"] ? UTTypeAudiovisualContent : UTTypeItem] asCopy:YES];
        p.allowsMultipleSelection = [what isEqualToString:@"import"] || [what isEqualToString:@"song"];
        p.delegate = self;
        [self presentViewController:p animated:YES completion:nil];
    }
}
- (void)documentPicker:(UIDocumentPickerViewController *)p didPickDocumentsAtURLs:(NSArray<NSURL *> *)l {
    if ([self.kind isEqualToString:@"give"]) return;
    NSFileManager *m = NSFileManager.defaultManager;
    for (NSURL *u in l) {
        NSString *path = u.path;
        if ([self.kind isEqualToString:@"open"]) {
            if (![u.pathExtension.lowercaseString isEqualToString:@"real"]) {
                UIAlertController *a = [UIAlertController alertControllerWithTitle:nil message:@"Pick a .real project. Use Import for other models." preferredStyle:UIAlertControllerStyleAlert];
                [a addAction:[UIAlertAction actionWithTitle:@"OK" style:UIAlertActionStyleDefault handler:nil]];
                dispatch_async(dispatch_get_main_queue(), ^{ [self presentViewController:a animated:YES completion:nil]; });
                continue;
            }
            // Keep the project with the others, under a name that isn't taken.
            NSString *docs = NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject, *stem = u.lastPathComponent.stringByDeletingPathExtension;
            NSString *to = [docs stringByAppendingPathComponent:[stem stringByAppendingString:@".real"]];
            for (int i = 2; [m fileExistsAtPath:to]; i++) to = [docs stringByAppendingPathComponent:[NSString stringWithFormat:@"%@ %d.real", stem, i]];
            if (![m copyItemAtPath:path toPath:to error:nil]) continue;
            path = to;
        }
        real_picked(self.kind.UTF8String, path.UTF8String);
    }
    self.screen.dirty = YES;
}
- (BOOL)prefersHomeIndicatorAutoHidden { return NO; }
- (UIRectEdge)preferredScreenEdgesDeferringSystemGestures { return UIRectEdgeAll; }
- (UIStatusBarStyle)preferredStatusBarStyle { return UIStatusBarStyleLightContent; }
@end

/// Pictures out of a video in a format only the system reads. Leaves 0.jpg, 1.jpg and so on in dir and returns the seconds between them, or 0.
float real_stills(const char *path, const char *dir, int most, float fps, int side) {
    @autoreleasepool {
        AVURLAsset *a = [AVURLAsset assetWithURL:[NSURL fileURLWithPath:[NSString stringWithUTF8String:path]]];
        double secs = CMTimeGetSeconds(a.duration);
        if (!(secs > 0) || ![a tracksWithMediaType:AVMediaTypeVideo].count) return 0;
        double every = MAX(1.0 / fps, secs / most);
        AVAssetImageGenerator *g = [[AVAssetImageGenerator alloc] initWithAsset:a];
        g.appliesPreferredTrackTransform = YES;
        g.maximumSize = CGSizeMake(side, side);
        g.requestedTimeToleranceBefore = g.requestedTimeToleranceAfter = CMTimeMakeWithSeconds(every / 2, 600);
        int n = 0;
        for (int i = 0; i < most && i * every < secs; i++) @autoreleasepool {
            CGImageRef c = [g copyCGImageAtTime:CMTimeMakeWithSeconds(i * every, 600) actualTime:NULL error:NULL];
            if (!c) break;
            NSData *d = UIImageJPEGRepresentation([UIImage imageWithCGImage:c], 0.85);
            CGImageRelease(c);
            if (![d writeToFile:[NSString stringWithFormat:@"%s/%d.jpg", dir, n] atomically:NO]) break;
            n++;
        }
        return n ? every : 0;
    }
}

@interface AppDelegate : UIResponder <UIApplicationDelegate, MXMetricManagerSubscriber>
@property(nonatomic, strong) UIWindow *window;
@end
@implementation AppDelegate
// Why the system ended the app, told by the system the next time it opens.
- (void)didReceiveDiagnosticPayloads:(NSArray<MXDiagnosticPayload *> *)l {
    for (MXDiagnosticPayload *p in l) for (MXCrashDiagnostic *c in p.crashDiagnostics) {
        NSString *stack = [[NSString alloc] initWithData:c.callStackTree.JSONRepresentation encoding:NSUTF8StringEncoding] ?: @"";
        NSString *s = [NSString stringWithFormat:@"Ended %@ on iOS %@: %@, exception %@ code %@ signal %@\n%@", p.timeStampEnd, c.metaData.osVersion, c.terminationReason, c.exceptionType, c.exceptionCode, c.signal, [stack substringToIndex:MIN(stack.length, 6000)]];
        real_report(s.UTF8String);
    }
}
- (void)didReceiveMetricPayloads:(NSArray<MXMetricPayload *> *)l {
    for (MXMetricPayload *p in l) if (p.applicationExitMetrics) real_report([NSString stringWithFormat:@"Exits by %@: %@", p.timeStampEnd, [[NSString alloc] initWithData:p.applicationExitMetrics.JSONRepresentation encoding:NSUTF8StringEncoding]].UTF8String);
}
- (BOOL)application:(UIApplication *)a didFinishLaunchingWithOptions:(NSDictionary *)o {
    // Mixes with other music and follows the mute switch.
    [AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryAmbient error:nil];
    [AVAudioSession.sharedInstance setActive:YES error:nil];
    NSString *docs = NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject;
    NSString *sup = [NSSearchPathForDirectoriesInDomains(NSApplicationSupportDirectory, NSUserDomainMask, YES).firstObject stringByAppendingPathComponent:@"real"];
    real_init(sup.UTF8String, docs.UTF8String, [NSTemporaryDirectory() stringByAppendingPathComponent:@"real"].UTF8String);
    [MXMetricManager.sharedManager addSubscriber:self];
    self.window = [[UIWindow alloc] initWithFrame:UIScreen.mainScreen.bounds];
    self.window.rootViewController = [Main new];
    [self.window makeKeyAndVisible];
#if TARGET_OS_SIMULATOR
    // The build test can't touch the screen, so it asks for things by name.
    Main *m = (Main *)self.window.rootViewController;
    int t;
    notify_register_dispatch("app.real.try.tap", &t, dispatch_get_main_queue(), ^(int _) {
        CGSize z = m.view.bounds.size; CGFloat k = m.view.contentScaleFactor;
        float x = z.width * 0.55 * k, y = z.height * 0.3 * k;
        real_touch(0, 7, x, y); m.screen.dirty = YES;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC * 3 / 2), dispatch_get_main_queue(), ^{ real_touch(2, 7, x, y); m.screen.dirty = YES; });
    });
    notify_register_dispatch("app.real.try.export", &t, dispatch_get_main_queue(), ^(int _) {
        NSString *f = [NSTemporaryDirectory() stringByAppendingPathComponent:@"Try.glb"];
        [@"try" writeToFile:f atomically:YES encoding:NSUTF8StringEncoding error:nil];
        NOTE(@"picker opens");
        [m ask:[@"give:" stringByAppendingString:f]];
    });
    notify_register_dispatch("app.real.try.close", &t, dispatch_get_main_queue(), ^(int _) { NOTE(@"picker closes"); [m dismissViewControllerAnimated:YES completion:nil]; });
#endif
    return YES;
}
@end

int main(int argc, char *argv[]) { @autoreleasepool { return UIApplicationMain(argc, argv, nil, NSStringFromClass(AppDelegate.class)); } }
