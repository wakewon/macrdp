// Synthetic events only. Never post to a user's desktop.
#import <Cocoa/Cocoa.h>
#include <unistd.h>
static int seen[24], received[24], blocked[24];
static CGEventRef filter(CGEventTapProxy p, CGEventType t, CGEventRef e, void *ctx) {
    if (!e || t>=24) return e;
    seen[t]++;
    if (CGEventGetIntegerValueField(e,kCGEventSourceUnixProcessID)!=getpid()) {
        blocked[t]++;
        return NULL;
    }
    return e;
}
static void drain(void){
    NSDate *end=[NSDate dateWithTimeIntervalSinceNow:0.15];
    while(end.timeIntervalSinceNow>0) {
        NSEvent *e=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:end inMode:NSDefaultRunLoopMode dequeue:YES];
        if(!e) continue;
        if(e.type<24) received[e.type]++;
        if(e.type>22) [NSApp sendEvent:e];
    }
}
int main(void){ @autoreleasepool {
    bool hosted=getenv("RUNNER_ENVIRONMENT") && !strcmp(getenv("RUNNER_ENVIRONMENT"),"github-hosted") && getenv("GITHUB_ACTIONS");
    CGEventSourceRef src=CGEventSourceCreate(kCGEventSourceStateCombinedSessionState);
    int kinds[]={1,2,3,4,22};
    CGEventRef events[5];
    for(int i=0;i<5;i++){
        events[i]=i==4?CGEventCreateScrollWheelEvent(src,kCGScrollEventUnitLine,2,3,0):CGEventCreateMouseEvent(src,kinds[i],CGPointMake(200,200),i<2?0:1);
        CGEventSetFlags(events[i],0);
        if(i!=4)CGEventSetIntegerValueField(events[i],kCGMouseEventClickState,1);
        printf("generated type=%d ownPID=%d\n",kinds[i],CGEventGetIntegerValueField(events[i],41)==getpid());
    }
    if(!hosted)return 0;
    if(!CGPreflightPostEventAccess() || !AXIsProcessTrusted()){
        puts("::warning::No Accessibility permission. Skipping dispatch and active tap.");return 0;
    }
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [NSApp finishLaunching];
    NSWindow *w=[[NSWindow alloc]initWithContentRect:NSScreen.mainScreen.frame styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    [w makeKeyAndOrderFront:nil]; [NSApp activateIgnoringOtherApps:YES]; drain();
    CGEventPost(kCGHIDEventTap,CGEventCreateMouseEvent(src,kCGEventMouseMoved,CGPointMake(200,200),0)); drain();
    for(int pass=0;pass<2;pass++){
        if(pass){
            CFMachPortRef tap=CGEventTapCreate(kCGSessionEventTap,kCGHeadInsertEventTap,0,0x40001e,filter,NULL);
            if(!tap){puts("::warning::No event tap");return 0;}
            CFRunLoopAddSource(CFRunLoopGetCurrent(),CFMachPortCreateRunLoopSource(NULL,tap,0),kCFRunLoopDefaultMode);
        }
        memset(received,0,sizeof(received));
        for(int i=0;i<5;i++){CGEventPost(kCGHIDEventTap,events[i]);drain();}
        for(int i=0;i<5;i++){int t=kinds[i];printf("filter=%d type=%d seen=%d blocked=%d app=%d\n",pass,t,seen[t],blocked[t],received[t]);}
    }
    return 0;
}}
