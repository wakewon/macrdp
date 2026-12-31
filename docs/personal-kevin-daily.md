# Personal daily build

This branch starts at [wakewon's session and mobile preview](https://github.com/wakewon/macrdp/commit/5365abdfb491d0c5b9cc139b782b63823c6aa1da) and incorporates [upstream v1.0.2](https://github.com/clintcan/macrdp/tree/6a73002). Keep this integration separate from the preview branch and upstream pull requests.

## Contribution history

Reviewed [Kevin Swiber's iPad branch through 33feaf7](https://github.com/kevinswiber/macrdp/tree/33feaf7e6fe11945c56a6de296698b3c9bb2819c).

- [Graphics through 807b688](https://github.com/kevinswiber/macrdp/commit/807b688) covers scroll reuse, sparse Retina repairs, parallel ZGFX compression, acknowledgment wakeups, VideoToolbox recovery, optional low-latency encoding and decoder tests.
- [4e82f07](https://github.com/kevinswiber/macrdp/commit/4e82f07) distinguishes silence from a stalled stream. The existing session-specific capture target is retained.
- Selected the pixel wheel handling from [abd5c46](https://github.com/kevinswiber/macrdp/commit/abd5c46), Control-Up handling from [16f3cce](https://github.com/kevinswiber/macrdp/commit/16f3cce) and address wait and power assertions from [c3a1658](https://github.com/kevinswiber/macrdp/commit/c3a1658).
- Integration here wires the new options into the existing configuration, permission checks, capture loop and localized controller. The existing virtual display lifetime, privacy controls, audio routing and ordinary two-finger gestures remain in place.

Client-specific hardware video negotiation and exclusive audio, adaptive mirroring, window relocation and direct touch/Dock gesture remapping are excluded. They require a compatible client or would change local display, sound or gesture behavior.

## Integration on v1.0.2

The [listener readiness fix](https://github.com/clintcan/macrdp/pull/460) and [port documentation](https://github.com/clintcan/macrdp/pull/459) from Kevin Swiber are already in upstream. The iPad branch remains at the revision above.

This build keeps display creation deferred until a session needs it. After disconnect, a retained desktop can return to the configured size if a local screen mirrors it and the size difference is large. A new or active capture takes precedence. The macOS client keeps H.264 blank recovery. The controller continues to report saving and restarting separately.

## Trying the build

The controller's **Optimize scrolling and Retina redraws** option defaults to on. It applies when the session uses Progressive. Clients negotiating AVC keep using H.264. To compare scroll behavior on a Progressive session, disable this option, save and reconnect with the same resolution and scaling.

| Config key | Default | Effect |
| --- | --- | --- |
| PROGRESSIVE_MOTION | 1 | Allow scroll reuse and sparse repaint optimizations on the Progressive path |
| VT_LOW_LATENCY | 0 | Request low-latency VideoToolbox encoding |
| PIXEL_SCROLL | 0 | Accumulate wheel input as pixel deltas |
| CTRL_UP_MISSION_CONTROL | 0 | Route remote Control-Up to Mission Control |
| WAIT_FOR_ADDRESS | 0 | Wait for the configured bind address at startup |
| KEEP_AWAKE_WHILE_CONNECTED | 0 | Request a power assertion during a session |

The last two options are file-only in the controller. Each is also available as a server flag. No configuration changes are needed for the default build.
