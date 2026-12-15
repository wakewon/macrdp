#![allow(dead_code)]
#[path="../src/refine.rs"] mod refine;
#[path="../src/capture/bitmap.rs"] mod candidate;
mod orig;
include!("strips.rs");
use refine::TileRect as R;
use ironrdp_graphics::image_processing::PixelFormat;
use std::hint::black_box;
const W:usize=3840;
const H:usize=2160;
const S:usize=W*4;
fn cpu()->f64 {
 unsafe {let mut t:libc::timespec=std::mem::zeroed();
 assert_eq!(libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,&mut t),0);
 t.tv_sec as f64*1000.0+t.tv_nsec as f64*1e-6}
}
fn rect(x:u16,y:u16,w:u16,h:u16)->R{R{x,y,w,h}}
fn decide(mode:usize,prev:&[u8],cur:&[u8],hint:&[R],scaled:bool)->Vec<R>{
 let full=rect(0,0,W as u16,H as u16);
 match mode {
  0=>if scaled || hint.is_empty() {vec![full]} else {hint.to_vec()},
  1=>{let small=if !scaled && hint.len()==1 {let r=hint[0];orig::small_native_rect(r.x.into(),r.y.into(),r.w.into(),r.h.into(),full.w,full.h)} else {None};
       orig::damage(Some(prev),cur,S,full.w,full.h,small)}
  _=>{let valid=if scaled{None}else{hint.iter().map(|r|candidate::native_rect(r.x.into(),r.y.into(),r.w.into(),r.h.into(),full.w,full.h)).collect::<Option<Vec<_>>>()};
      candidate::damage(Some(prev),cur,S,full.w,full.h,valid.as_deref())}
 }
}
fn encode(rects:&[R],cur:&[u8],mut replay:Option<&mut[u8]>,cll:u8)->(usize,usize,usize) {
 let(mut size,mut strips,mut pixels)=(0,0,0);
 for r in rects{
 for (x,y,w,h) in split_strips(r.x,r.y,r.w,r.h){
 let bytes=w as usize*4;let mut buf=Vec::with_capacity(bytes*h as usize);
 for row in y..y+h {
 let start=row as usize*S+x as usize*4;
 let range=start..start+bytes;
 buf.extend_from_slice(&cur[range.clone()]);
 if let Some(ref mut frame)=replay{frame[range.clone()].copy_from_slice(&cur[range]);}
 }
 let compressed=ironrdp_nscodec::encoder::encode(&buf,w,h,bytes,PixelFormat::BgrA32,cll);
 size+=black_box(compressed).len();strips+=1;pixels+=w as usize*h as usize;
 }
 }
 (size,strips,pixels)
}
fn flip(frame:&mut[u8],r:R) {
 for y in r.y..r.y+r.h {for x in r.x..r.x+r.w{
 let i=y as usize*S+x as usize*4;
 for p in &mut frame[i..i+3]{*p^=255}
 }}
}
fn main(){
 let repeats:usize=std::env::args().nth(1).unwrap_or("9".into()).parse().unwrap();
 let cll:u8=std::env::args().nth(2).unwrap_or("3".into()).parse().unwrap();
 let src=image::load_from_memory(include_bytes!("../docs/images/manual/settings-media.png")).unwrap().to_rgba8();
 let mut base=vec![0;H*S];
 for y in 0..H {for x in 0..W {
 let [r,g,b,_]=src.get_pixel(x as u32%src.width(),y as u32%src.height()).0;
 base[y*S+x*4..y*S+x*4+4].copy_from_slice(&[b,g,r,255]);
 }}
 let full=rect(0,0,3840,2160);
 let tiny=[rect(471,503,2,26),rect(3612,9,84,24)];
 let broad=[rect(320,384,960,512),rect(3456,0,384,64)];
 println!("case,strategy,bytes,strips,pixels,diff_ms,encode_ms,total_ms,p90_total_ms");
 let run=|name:&str,cur:&[u8],hint:&[R],scaled:bool| {
 let mut metrics=[(0,0,0);3];let mut times=vec![vec![];3];
 for round in 0..=repeats {
 for k in 0..3 {
 let m=(round+k)%3;
 if round==0 {
 let mut copy=base.clone();
 let rs=decide(m,&base,cur,hint,scaled);
 metrics[m]=encode(&rs,cur,Some(&mut copy),cll);
 assert!(copy==cur,"stale pixels {name} {m}");
 }else{
 let start=cpu();
 let rs=black_box(decide(m,black_box(&base),black_box(cur),hint,scaled));
 let mid=cpu();
 let got=encode(&rs,cur,None,cll);
 let end=cpu();assert_eq!(got,metrics[m]);times[m].push([mid-start,end-mid,end-start]);
 }
 }
 }
 for m in 0..3 {
 let (sz,n,px)=metrics[m];
 let mut med=[0.0;3];let mut p90=0.0;
 for i in 0..3 {times[m].sort_by(|a,b|a[i].total_cmp(&b[i]));med[i]=times[m][repeats/2][i];p90=times[m][(repeats*9-1)/10][i];}
 println!("{name},{},{sz},{n},{px},{:.5},{:.5},{:.5},{:.5}",["main","391","roi"][m],med[0],med[1],med[2],p90);
 }
 };
 let mut cur=base.clone();
 for r in tiny{flip(&mut cur,r)}
 run("caret_clock",&cur,&tiny,false);
 run("broad",&cur,&broad,false);
 run("full_hint",&cur,&[full],false);
 run("scaled",&cur,&[full],true);
 run("unchanged",&base,&broad,false);
 run("redundant_small",&base,&tiny,false);
 cur.copy_from_slice(&base);
 let scroll=rect(359,95,902,1068);
 for y in 95..1163 {let i=y*S+359*4;cur[i..i+902*4].copy_from_slice(&base[i+32*S..i+32*S+902*4]);}
 run("scroll",&cur,&[scroll],false);
 run("scroll_broad",&cur,&[rect(320,64,1152,1248)],false);
 cur.copy_from_slice(&base);
 for i in 0..40{for x in [402,3688]{flip(&mut cur,rect(x,50+i*50,8,15))}}
 run("columns",&cur,&[rect(402,50,8,1965),rect(3688,50,8,1965)],false);
 cur.copy_from_slice(&base);
 for i in 0..32{flip(&mut cur,rect(16+i*116,17+i*61,12,17))}
 run("sparse32",&cur,&(0..32).map(|i|rect(16+i*116,17+i*61,12,17)).collect::<Vec<_>>(),false);
 cur.copy_from_slice(&base);
 flip(&mut cur,full);run("dense",&cur,&[full],false);
}
