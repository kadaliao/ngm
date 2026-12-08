#!/bin/sh
# Test media for the media scene, made with ffmpeg: an H.264 MP4 with a
# tone, a VP9 WebM with alpha and an Opus tone, and an MP3 of music-like
# chords. Not kept in git; run this once.
set -e
cd "$(dirname "$0")/public"
ffmpeg -v error -y -f lavfi -i "testsrc2=size=640x360:rate=30:duration=6" -f lavfi -i "sine=frequency=440:duration=6:sample_rate=48000" \
  -c:v libx264 -pix_fmt yuv420p -c:a aac -b:a 128k -shortest clip.mp4
ffmpeg -v error -y -f lavfi -i "color=c=black@0.0:size=320x320:rate=30:duration=4,format=yuva420p,geq=lum='128+100*sin(X/20+T*3)':cb=180:cr=90:a='if(lt(hypot(X-160,Y-160),140+10*sin(T*4)),255,0)'" \
  -f lavfi -i "sine=frequency=660:duration=4:sample_rate=48000" \
  -c:v libvpx-vp9 -pix_fmt yuva420p -auto-alt-ref 0 -b:v 1M -c:a libopus -shortest badge.webm
ffmpeg -v error -y -f lavfi -i "sine=frequency=220:duration=8:sample_rate=44100" -f lavfi -i "sine=frequency=277:duration=8:sample_rate=44100" \
  -filter_complex "amix=inputs=2,volume=0.8" -c:a libmp3lame -b:a 160k music.mp3
