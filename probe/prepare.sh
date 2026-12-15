set -eu
git show ddfe91d3834df981b93342426ff5750fad63db8e:src/capture/bitmap.rs >probe/orig.rs
sed -n '/^const MAX_BITMAP_UPDATE_PIXELS:/p; /^pub(crate) fn split_strips(/,/^}/p' src/capture.rs >probe/strips.rs
cp Cargo.lock probe/Cargo.lock
