TJA Pocket third-party license records
======================================

Everything in this directory ships inside the APK so the licences can be read
offline. The settings screen reads manifest.tsv and shows one entry per line.

  manifest.tsv          Display order: <asset path><TAB><title>
  texts/                Verbatim licence texts, one file per licence
  rust-crates.tsv       Every crate Cargo.lock resolves, with its licence and
                        copyright line
  android-libraries.tsv Every module the release classpath resolves
  asset-rights.tsv      Rights record for the non-code assets that ship, used by
                        the :app:verifyDistributionAssets release gate
  tjapocket.txt         Notice for TJA Pocket itself
  opentaiko-mit.txt     Notice for the OpenTaiko-derived compatibility code

Regenerating
------------
  powershell -File scripts/collect-licenses.ps1
  gradle -q :app:dependencies --configuration releaseRuntimeClasspath > gradle-deps-release.txt
  powershell -File scripts/collect-android-licenses.ps1

collect-licenses.ps1 writes texts/<licence>.txt only when the file is absent, so
a reviewed text is never overwritten. :app:verifyLicenseAssets fails the build
when Cargo.lock or the release classpath resolves a component that these
inventories do not record, or when a file here is missing from manifest.tsv.

Licence ids in texts/ are shared by every ecosystem: android-libraries.tsv names
the same "apache-2.0" text that the Rust crates use, so the Apache-2.0 body is
stored once.

TJA Pocket itself is proprietary. These third-party notices do not grant any
right to redistribute or modify TJA Pocket.

Complete package notices
------------------------
Run python scripts/collect-package-notices.py after refreshing both inventories.
Use --check to compare against local exact-version package caches. rust-notices.txt
and android-notices.txt preserve full upstream LICENSE/NOTICE documents and
Android SDK embedded OSS notices; the latter also records upstream POM files.
Literal U+FFFD characters already present in upstream SDK template text are
represented explicitly as \uFFFD, without guessing the missing punctuation.
notice-index.tsv records each component block with UTF-8 byte bounds and SHA-256.
Release gates require complete indexed blocks for resolved dependencies and
compare every staged asset with the final release AAB.
