#import <Cocoa/Cocoa.h>
#import <CoreGraphics/CoreGraphics.h>

// Private CoreGraphics SPI. Keep one display per helper lifetime. Closing stdin
// (including on host crash) tears it down without targeting any other display.
@interface NSObject (AstrionDisplay)
- (id)initWithDescriptor:(id)descriptor;
- (id)initWithWidth:(NSUInteger)width height:(NSUInteger)height refreshRate:(double)hz;
- (BOOL)applySettings:(id)settings;
- (CGDirectDisplayID)displayID;
- (void)setDispatchQueue:(dispatch_queue_t)queue;
@end

int main(int argc, char **argv) { @autoreleasepool {
    if (argc != 6) return 2;
    int width = atoi(argv[1]), height = atoi(argv[2]), scale = atoi(argv[3]);
    if (width < 800 || height < 600 || width > 3840 || height > 2160 || (scale != 1 && scale != 2)) return 2;
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
    id descriptor = [NSClassFromString(@"CGVirtualDisplayDescriptor") new];
    if (!descriptor) return 3;
    [descriptor setDispatchQueue:dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0)];
    [descriptor setValuesForKeysWithDictionary:@{
        @"vendorID": @0x4153, @"productID": @417, @"serialNum": @(strtoul(argv[4], NULL, 10)),
        @"name": [NSString stringWithUTF8String:argv[5]], @"maxPixelsWide": @(width*scale),
        @"maxPixelsHigh": @(height*scale), @"sizeInMillimeters": [NSValue valueWithSize:NSMakeSize(width*.22,height*.22)]
    }];
    __attribute__((objc_precise_lifetime)) id display = [[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:descriptor];
    id settings = [NSClassFromString(@"CGVirtualDisplaySettings") new];
    id mode = [[NSClassFromString(@"CGVirtualDisplayMode") alloc] initWithWidth:width height:height refreshRate:60];
    if (!mode || !settings || !display) return 3;
    [settings setValue:@(scale == 2) forKey:@"hiDPI"];
    [settings setValue:@[mode] forKey:@"modes"];
    if (![display applySettings:settings]) return 4;
    for (int i = 0; i < 40; ++i) {
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]];
        CGDirectDisplayID did = [display displayID];
        CGDisplayModeRef current = did ? CGDisplayCopyDisplayMode(did) : NULL;
        if (!current) continue;
        BOOL ready = CGDisplayIsOnline(did) && !CGDisplayIsInMirrorSet(did) && CGDisplayModeGetWidth(current) == width && CGDisplayModeGetHeight(current) == height && CGDisplayModeGetPixelWidth(current) == width * scale;
        CGDisplayModeRelease(current);
        if (!ready || i < 7) continue;
        printf("{\"id\":%u}\n", did); fflush(stdout);
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{ while (getchar() != EOF) {} exit(0); });
        [[NSRunLoop currentRunLoop] run];
        return 0;
    }
    return 5;
} }
