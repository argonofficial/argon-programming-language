#!/bin/sh
# Prints the tests badge as SVG. Usage: badge.sh <workflow result>
set -eu

if [ "${1:-}" = "success" ]; then
    text="passing"
    color="#2ea44f"
else
    text="failed"
    color="#d73a49"
fi

cat <<SVG
<svg xmlns="http://www.w3.org/2000/svg" width="100" height="20" role="img" aria-label="tests: $text">
  <title>tests: $text</title>
  <clipPath id="r"><rect width="100" height="20" rx="3"/></clipPath>
  <g clip-path="url(#r)">
    <rect width="42" height="20" fill="#555"/>
    <rect x="42" width="58" height="20" fill="$color"/>
  </g>
  <g fill="#fff" text-anchor="middle" font-family="Verdana,DejaVu Sans,sans-serif" font-size="11">
    <text x="21" y="14">tests</text>
    <text x="71" y="14">$text</text>
  </g>
</svg>
SVG
