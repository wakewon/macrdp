from pathlib import Path
p=Path('src/privacy/local_input.rs')
s=p.read_text().replace('    if event.is_null()', '''    if !event.is_null() && matches!(kind, 1..=4 | 22) {
        eprintln!("FILTER kind={} own={}",kind,unsafe{CGEventGetIntegerValueField(event,41)} == i64::from(std::process::id()));
    }
    if event.is_null()''')
p.write_text(s)
p=Path('src/input.rs')
s=p.read_text().replace('            ev.set_flags(self.mouse_flags(remapped));','            eprintln!("POST button {:?}",etype);\n            ev.set_flags(self.mouse_flags(remapped));')
s=s.replace('            // Carry the held modifiers so Shift+scroll', '            eprintln!("POST scroll");\n            // Carry the held modifiers so Shift+scroll')
p.write_text(s)
root=Path(__file__).parent
p=root/'board.swift'
s=p.read_text().replace('window.ignoresMouseEvents = true','window.ignoresMouseEvents = false').replace('    override var isFlipped', '''    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { record("left") }
    override func rightMouseDown(with event: NSEvent) { record("right") }
    override func scrollWheel(with event: NSEvent) { record("wheel") }
    func record(_ name: String) {
        print("APP received",name)
        try! Data().write(to: URL(fileURLWithPath: name))
    }
    override var isFlipped''')
p.write_text(s)
p=root/'client.c'
s=p.read_text().replace('// No input,','// Synthetic pointer input, no').replace('#include <freerdp/update.h>','#include <freerdp/update.h>\n#include <freerdp/input.h>')
a=s.index('        if (!final && paints')
b=s.index('        if (final && !edited',a)
s=s[:a]+'''        if (paints && !bad && caret==0) {
            UINT16 events[]={PTR_FLAGS_MOVE,PTR_FLAGS_BUTTON1|PTR_FLAGS_DOWN,PTR_FLAGS_BUTTON1,
                PTR_FLAGS_BUTTON2|PTR_FLAGS_DOWN,PTR_FLAGS_BUTTON2,PTR_FLAGS_WHEEL|120,
                PTR_FLAGS_WHEEL|120,PTR_FLAGS_WHEEL|120};
            for(size_t i=0;i<sizeof(events)/sizeof(events[0]);++i) {
                if(!freerdp_input_send_mouse_event(ctx->input,events[i],w/2,h/2))return 2;
                usleep(180000);
            }
            sleep(1);
            printf("RECEIVED left=%d right=%d wheel=%d\\n",!access("left",F_OK), !access("right",F_OK),!access("wheel",F_OK));
            return access("left",F_OK)||access("right",F_OK)||access("wheel",F_OK);
        }
'''+s[b:]
p.write_text(s)
p=root/'run.sh'
s=p.read_text().replace('            print(f"Native', '''            if kind!="virtual-keep":
                args += ["--"+kind.split("-")[1]+"-primary","--no-lock-on-disconnect"]
            print(f"Native''').replace('                if board.poll() is not None or not (path / "idle").exists():','                time.sleep(5)\n                if board.poll() is not None:')
s=s.replace('cases = ("scaled", "native", "virtual", "virtual-ios-1x", "scaled-large")','cases = ("virtual-keep","virtual-shield","virtual-detach")')
p.write_text(s)
