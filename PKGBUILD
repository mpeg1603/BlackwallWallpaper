# Maintainer: mpeg1603
pkgname=blackwall
pkgver=0.9.2
pkgrel=1
pkgdesc="Wayland live wallpaper utility: GPU effects + image wallpapers with per-monitor daemon control"
arch=('x86_64')
url="https://github.com/mpeg1603/BlackwallWallpaper"
license=('MIT')
depends=('gcc-libs' 'glibc' 'vulkan-icd-loader' 'wayland')
makedepends=('cargo')
options=('!lto')

build() {
  cd "$startdir"
  export CARGO_HOME="$srcdir/cargo-home"
  cargo fetch --locked
  cargo build --release --locked
}

check() {
  cd "$startdir"
  export CARGO_HOME="$srcdir/cargo-home"
  cargo test --release --locked
}

package() {
  cd "$startdir"
  install -Dm755 target/release/blackwall "$pkgdir/usr/bin/$pkgname"
  install -Dm644 packaging/blackwall.service "$pkgdir/usr/lib/systemd/user/$pkgname.service"
  install -Dm644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
  install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}