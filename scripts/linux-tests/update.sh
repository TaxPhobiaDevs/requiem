# The app was killed after downloading an update: the next launch installs it.
cd /src
# Two "releases": 1.0.0 installed, 1.1.0 downloaded beside it. Built without ffmpeg (not what's tested).
build() {
  v=$1; out=/tmp/rel-$v/Tempo-linux-x64; mkdir -p $out
  sed -E "s/^version = \"[^\"]*\"/version = \"$v\"/" Cargo.toml > /tmp/Cargo.toml.$v
  cp Cargo.toml /tmp/Cargo.toml.orig; cp Cargo.lock /tmp/Cargo.lock.orig
  cp /tmp/Cargo.toml.$v Cargo.toml
  CARGO_TARGET_DIR=/target cargo build -q -p tempo 2>&1 | grep -E "^error" -A5 || true
  cp /tmp/Cargo.toml.orig Cargo.toml; cp /tmp/Cargo.lock.orig Cargo.lock
  cp /target/debug/tempo $out/
  cp crates/app/assets/io.github.taxphobiadevs.Tempo.desktop $out/ && cp crates/app/assets/glyph-icon/256.png $out/io.github.taxphobiadevs.Tempo.png
  printf "Tempo $v for Linux (x86-64)\n" > $out/README.txt
  echo "only-in-$v" > $out/marker-$v.txt
}
build 1.0.0; build 1.1.0
# Install 1.0.0 in the "home folder".
mkdir -p /root/apps && cp -r /tmp/rel-1.0.0/Tempo-linux-x64 /root/apps/Tempo
mkdir -p /root/apps/.tempo-update
cp -r /tmp/rel-1.1.0/Tempo-linux-x64 /root/apps/.tempo-update/
Xorg :99 -config /xorg.conf -noreset -logfile /tmp/x.log >/dev/null 2>&1 &
sleep 2
export DISPLAY=:99; openbox >/dev/null 2>&1 & sleep 1
export DISPLAY=:99 XDG_SESSION_TYPE=x11 HOME=/root TEMPO_LOG=1
echo "--- after a crash: $(head -1 /root/apps/Tempo/README.txt), pending: $(ls /root/apps/.tempo-update 2>/dev/null)"
/root/apps/Tempo/tempo > /tmp/run.txt 2>&1 &
sleep 6; echo "--- next launch:"; grep -E "installing|^Tempo 1" /tmp/run.txt; echo "installed: $(head -1 /root/apps/Tempo/README.txt)"; pgrep -a tempo | head -2; pkill -TERM tempo
