// Cache raw representations in memory only. Never print or persist the original clipboard.
#import <Cocoa/Cocoa.h>
#import <ApplicationServices/ApplicationServices.h>
int main(void) { @autoreleasepool {
    PasteboardRef board = NULL;
    if (PasteboardCreate(kPasteboardClipboard, &board)) return 1;
    PasteboardSynchronize(board);
    ItemCount count=0;
    if (PasteboardGetItemCount(board, &count)) return 2;
    NSMutableArray *all = [NSMutableArray array];
    NSUInteger bytes=0;
    for (ItemCount i=1;i<=count;i++) {
        PasteboardItemID item=NULL;CFArrayRef types=NULL;
        if (PasteboardGetItemIdentifier(board,i,&item) || PasteboardCopyItemFlavors(board,item,&types)) return 3;
        NSMutableDictionary *dict=[NSMutableDictionary dictionary];
        for (NSString *type in CFBridgingRelease(types)) {
            CFDataRef data=NULL;PasteboardFlavorFlags flags=0;
            if (PasteboardGetItemFlavorFlags(board,item,(__bridge CFStringRef)type,&flags) || (flags & kPasteboardFlavorPromised)) return 4;
            if (PasteboardCopyItemFlavorData(board,item,(__bridge CFStringRef)type,&data)) return 5;
            bytes+=CFDataGetLength(data); if(bytes>8000000) return 6;
            dict[type]=@[CFBridgingRelease(data),@(flags)];
        }
        [all addObject:dict];
    }
    if (PasteboardSynchronize(board)&kPasteboardModified) return 7;
    puts("{\"ready\":true}");fflush(stdout);getchar();
    PasteboardSynchronize(board);
    if (![[NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString] isEqualToString:@"ASTRION_CU_ONLY_417"]) return 8;
    if (PasteboardClear(board)) return 9;
    for (NSUInteger i=0;i<all.count;i++) {
        NSDictionary *dict=all[i];
        for(NSString *type in dict) {
            NSArray *v=dict[type];
            if(PasteboardPutItemFlavor(board,(PasteboardItemID)(i+1),(__bridge CFStringRef)type,(__bridge CFDataRef)v[0],[v[1] unsignedIntValue])) return 10;
        }
    }
    puts("{\"restored\":true}");fflush(stdout);CFRelease(board);
} return 0; }
