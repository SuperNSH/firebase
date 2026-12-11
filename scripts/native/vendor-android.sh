#!/usr/bin/env bash
set -euo pipefail
app=${1:?usage: vendor-android.sh <app directory>}
cd "$app"
nsh-native-deps android add \
  com.google.firebase:firebase-analytics:24.0.0 \
  com.google.firebase:firebase-crashlytics:21.0.1 \
  com.google.firebase:firebase-installations:20.0.0 \
  com.google.firebase:firebase-messaging:26.0.1
du -sh android/maven
