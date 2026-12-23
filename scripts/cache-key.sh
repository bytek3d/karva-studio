#!/usr/bin/env bash
# Yayın derlemesinin önbellek anahtarı: bağımlılıklar, derleme ayarları ve rustc. Programın kendi sürümü katılmaz,
# yoksa her yeni sürümde önbellek boşa giderdi
set -euo pipefail
{
  rustc -V
  awk '/^name = "(karva-studio|karva-shell|mesh-core)"/ { print; getline; next } 1' Cargo.lock
  cat Cargo.toml src-tauri/Cargo.toml crates/*/Cargo.toml | grep -v '^version = '
} | tr -d '\r' | sha256sum | cut -c1-20
