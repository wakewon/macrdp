from pathlib import Path
import sys
s=Path(__file__).with_suffix('.rs').read_text()
p=Path('src/progressive.rs')
if sys.argv[1]=='baseline':
    s=s.replace('[false,true]', '[false]').replace('let mut commands=0;', 'let commands=0;')
    code='total+=encode(W as u16,H as u16,after,Some(before),i as u32).unwrap().unwrap().len();'
else:
    code='''let u=encode_update(W as u16,H as u16,after,Some(before),i as u32,motion.then(Motion::default)).unwrap();
            commands+=u.copies.len();
            total+=u.bitmap.map_or(0,|b|b.len());'''
p.write_text(p.read_text()+s.replace('// MEASURE',code))
