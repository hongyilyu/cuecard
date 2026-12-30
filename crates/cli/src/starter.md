Save {{What}} to Cuecard with this command. On a Mac, if `cuecard` isn't found, use `/Applications/Cuecard.app/Contents/MacOS/cuecard`.

cuecard add --title "<title>" --tags "<tags>" --choices '[
  {"name": "<Name>", "options": ["<default>", "<another>"]},
  {"name": "<Name of a part I type each time>"}
]' <<'EOF'
<The prompt, with {{<Name>}} for each part that changes>
EOF

Leave out `--choices` if nothing in the prompt changes from one use to the next.
