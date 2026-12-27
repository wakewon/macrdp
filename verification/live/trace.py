"""Instrument only disposable builds. Record the synthetic pixel before queueing
and whether a server damage rectangle contains it. No captured images saved."""
from pathlib import Path
import sys
path = Path(sys.argv[1]) / 'src/capture.rs'
s = path.read_text().replace("move |sample, _| {", "move |sample: CMSampleBuffer, _| {")
tag = "on_sample.queue.lock().unwrap().push(sample);"
assert s.count(tag) == 1
s = s.replace(tag, """
                    if let Some(pb) = sample.image_buffer() {
                        if let Ok(g) = pb.lock(CVPixelBufferLockFlags::READ_ONLY) {
                            let x = pb.width() as usize * 17 / 32;
                            let y = pb.height() as usize * 9 / 20;
                            if let Some(v) = g.as_slice().get(y*g.bytes_per_row()+4*x) {
                                eprintln!("TRACE {:?} SCK center={} content={}", std::time::SystemTime::now(), v, sample.frame_status().is_none_or(|s| s.has_content()));
                            }
                        }
                    }
                    """ + tag)
tag = '// Drain all these strips before taking the next sample.'
if tag in s:
    expr = 'rects.iter().any(|r| r.x<=cx && cx<r.x+r.w && r.y<=cy && cy<r.y+r.h)'
else:
    tag = '// Split oversized rects into strips so each BitmapUpdate stays'
    expr = 'rects.iter().any(|&(x,y,w,h)| x<=cx && cx<x+w && y<=cy && cy<y+h)'
    s = s.replace(tag, 'let (w,h,stride)=(pb_width,pb_height,stride_bytes);\n                ' + tag)
assert s.count(tag) == 1
s = s.replace(tag, """
            let (cx,cy) = ((usize::from(w)*17/32) as u16,(usize::from(h)*9/20) as u16);
            eprintln!("TRACE {:?} strips center={} hit={}", std::time::SystemTime::now(), src[usize::from(cy)*stride+usize::from(cx)*4], """+expr+""");
            """ + tag)
path.write_text(s)
