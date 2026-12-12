---
title: About USB camera bandwidth
description: Why camera streams can run out of USB bandwidth before Spot starts processing frames.
---

A USB 3 port carries USB 2.0 and SuperSpeed on separate wires. A Swyft camera is a USB 2.0 device, so it connects at `480M` even in a blue port or through a USB 3 cable. That speed is normal and doesn't indicate a bad cable.

On the J401, four USB-A sockets feed one hub. USB 2.0 cameras on those sockets share its 480 Mb/s uplink. SuperSpeed devices share a separate 5 Gb/s uplink. Both figures are signaling rates, not usable throughput. Devices can report the same link speed even when they compete for the same uplink.

## Why a stream can fail before detection

The USB host reserves time on the bus for each Swyft video stream. The reservation can be larger than the actual MJPEG traffic. If the host can't fit the reservation, the camera fails to start before Spot receives a frame.

Spot's kernel caps each MJPEG camera's reservation at 1536 bytes every 125 µs, about 98 Mb/s, so more cameras fit on a shared uplink.

## Why busy scenes can drop a camera

The cap also limits how large each frame can be. After packet headers, a capped camera can send about 101 KB per frame at 120 FPS.

MJPEG frames have no fixed size. Sharp, detailed scenes and the noise that high gain adds make frames larger; blur, flat surfaces, and darkness make them smaller. With the camera's default controls, three Swyfts at 1280×800 facing a shop ceiling produced 92 KB, 99 KB, and 107 KB frames. The 107 KB camera was the one facing a person and a ceiling full of trusses. With manual exposure 50 and gain 1, the same cameras produced 75 KB, 78 KB, and 93 KB frames.

A camera whose frames don't fit can't send them in time, so it marks them as corrupt. After a second of only corrupt frames, Spot reports the camera `disconnected` with an error saying so and reopens it, even though it's still plugged in.

Spot warns before that happens. When a camera's frames need 90% or more of its USB bandwidth, its error on the dashboard says what share they need. The warning stays for 10 s after the last such frame. To make frames smaller, lower gain, shorten exposure, or use a smaller mode. At 640×480, Swyft frames are about a third the size.

## What adds capacity

Separate root ports avoid sharing the same hub uplink. A hub on an existing port adds sockets, not another path back to the host, even if it has its own power supply.

A native SuperSpeed camera can use the faster path if it offers UVC MJPEG at the intended mode. A PCIe USB controller can add root ports if the carrier has a compatible expansion slot. GMSL2 and Ethernet cameras bypass USB, but Spot doesn't capture either natively.

See the [J401 port map](../../reference/jetson/#usb-host-ports) and [recommended wiring](../../how-to/add-camera/#wire-multiple-swyft-cameras).
