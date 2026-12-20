#import <Cocoa/Cocoa.h>
#import <CoreGraphics/CoreGraphics.h>
@interface NSObject (DisplaySPI)
- (id)initWithDescriptor:(id)descriptor;
- (id)initWithWidth:(NSUInteger)width height:(NSUInteger)height refreshRate:(double)hz;
- (BOOL)applySettings:(id)settings;
- (CGDirectDisplayID)displayID;
- (void)setDispatchQueue:(dispatch_queue_t)queue;
@end
int main(int argc,char **argv) { @autoreleasepool {
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
    id spec=[NSClassFromString(@"CGVirtualDisplayDescriptor") new];
    if(!spec) return 1;
    [spec setDispatchQueue:dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0)];
    [spec setValuesForKeysWithDictionary:@{@"vendorID":@1234,@"productID":@417,@"serialNum":@(getpid()),@"name":@"Astrion HiDPI Lab",@"maxPixelsWide":@2560,@"maxPixelsHigh":@1600,@"sizeInMillimeters":[NSValue valueWithSize:NSMakeSize(300,187.5)]}];
    id v=[[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:spec];
    id settings=[NSClassFromString(@"CGVirtualDisplaySettings") new];
    id mode=[[NSClassFromString(@"CGVirtualDisplayMode") alloc] initWithWidth:1280 height:800 refreshRate:60];
    [settings setValue:@1 forKey:@"hiDPI"];[settings setValue:@[mode] forKey:@"modes"];
    if(![v applySettings:settings]) return 2;
    for(int i=0;i<2;i++) {
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.2]];
        CGDirectDisplayID did=[v displayID];CGRect f=CGDisplayBounds(did);
        CGDisplayModeRef m=CGDisplayCopyDisplayMode(did);
        printf("{\"id\":%u,\"x\":%.0f,\"y\":%.0f,\"w\":%.0f,\"h\":%.0f,\"pixels\":%zu}\n",did,f.origin.x,f.origin.y,f.size.width,f.size.height,m?CGDisplayModeGetPixelWidth(m):0);fflush(stdout);if(m)CGDisplayModeRelease(m);
        if (getchar()==EOF)break;
    }
}return 0;}
