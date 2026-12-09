#!/bin/sh
wl-paste --type text --watch "$HOME/.local/bin/cliphist-store" &
wl-paste --type image --watch "$HOME/.local/bin/cliphist-store" &
wait
