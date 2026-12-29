
#[test]
fn feedback_scroll() {
    const W:usize=2388;
    const H:usize=1580;
    let mut data=Vec::new();
    for y in 0..H+5*117 {
        for x in 0..W {
            let n=if y%23<13 && (x/7+y/23)%13<8 && x%7<5 {22} else {238};
            data.extend_from_slice(&[n,n,n,255]);
        }
        data[(y*W+2)*4..(y*W+3)*4].copy_from_slice(&(y as u32 | 0xff000000).to_le_bytes());
    }
    for motion in [false,true] {
        let mut total=0;
        let mut commands=0;
        for i in 1..=5 {
            let frame=|j:usize| &data[4*W*j*117..4*W*(j*117+H)];
            let (before,after)=(frame(i-1),frame(i));
            // MEASURE
        }
        println!("synthetic scroll motion={motion} bitmap_bytes={total} copies={commands}");
    }
}
