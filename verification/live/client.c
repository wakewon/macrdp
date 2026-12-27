// Native FreeRDP 3 client. Check software-decoded pixels in memory only.
// No input, shared drives, clipboard, audio, screen dumps or external hosts.
#include <freerdp/freerdp.h>
#include <freerdp/gdi/gdi.h>
#include <freerdp/settings.h>
#include <freerdp/update.h>
#include <winpr/synch.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static unsigned paints;

static BOOL begin(rdpContext* ctx) {
    ctx->gdi->primary->hdc->hwnd->invalid->null = TRUE;
    return TRUE;
}

static BOOL end(rdpContext* ctx) {
    if (!ctx->gdi->primary->hdc->hwnd->invalid->null)
        ++paints;
    return TRUE;
}

static BOOL resize(rdpContext* ctx) {
    return gdi_resize(ctx->gdi, freerdp_settings_get_uint32(ctx->settings, FreeRDP_DesktopWidth),
                      freerdp_settings_get_uint32(ctx->settings, FreeRDP_DesktopHeight));
}

static BOOL connected(freerdp* rdp) {
    if (!gdi_init(rdp, PIXEL_FORMAT_BGRA32))
        return FALSE;
    rdp->context->update->BeginPaint = begin;
    rdp->context->update->EndPaint = end;
    rdp->context->update->DesktopResize = resize;
    const rdpGdi* g = rdp->context->gdi;
    printf("FreeRDP connected: GDI %dx%d, stride %u, NSCodec=%d\n", g->width, g->height,
           g->stride, freerdp_settings_get_bool(rdp->context->settings, FreeRDP_NSCodec));
    return TRUE;
}

static double elapsed(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec + ts.tv_nsec / 1e9;
}

static int white(const rdpGdi* g, int x, int y) {
    const BYTE* pixel = g->primary_buffer + (size_t)y * g->stride + 4 * x;
    int rgb = pixel[0] + pixel[1] + pixel[2];
    return rgb > 3 * 192 ? 1 : (rgb < 3 * 63 ? 0 : -1);
}

// Report only aggregate values in the black cell. Acceptance still requires
// the exact expected center, even if a white patch is found nearby.
static void marker_stats(const rdpGdi* g) {
    const int cx = g->width * 17 / 32, cy = g->height * 9 / 20;
    const int rx = g->width * 28 / 1000, ry = g->height * 46 / 1000;
    int x0 = rx, y0 = ry, x1 = -rx, y1 = -ry, light = 0, dark = 0, other = 0;
    for (int y = -ry; y <= ry; ++y) {
        for (int x = -rx; x <= rx; ++x) {
            const int value = white(g, cx + x, cy + y);
            if (value == 1) {
                ++light;
                if (x < x0) x0 = x;
                if (x > x1) x1 = x;
                if (y < y0) y0 = y;
                if (y > y1) y1 = y;
            } else if (!value) {
                ++dark;
            } else {
                ++other;
            }
        }
    }
    const BYTE* p = g->primary_buffer + (size_t)cy * g->stride + 4 * cx;
    printf("Decoded marker (%d,%d) center=%d white=%d black=%d other=%d",
           cx, cy, (p[0] + p[1] + p[2]) / 3, light, dark, other);
    if (light)
        printf(" relative white bounds=(%d,%d)..(%d,%d)", x0, y0, x1, y1);
    puts("");
}

static int differences(const rdpGdi* g, int final) {
    int bad = 0;
    for (int y = 0; y < 10; ++y) {
        for (int x = 0; x < 16; ++x) {
            const int center = x == 8 && y == 4;
            const int expected = center ? 0 : (x + y + final) % 2;
            const int cx = g->width * (2*x+1) / 32;
            const int cy = g->height * (2*y+1) / 20;
            // Check the dark area next to the stroke independently.
            bad += white(g, cx + (center ? g->width / 64 : 0), cy) != expected;
        }
    }
    return bad;
}

static int verify(rdpContext* ctx, int w, int h) {
    double started = elapsed(), scrolling = 0, stable = 0;
    int progress = -1, final = 0, bad = -1, caret = -1;
    // Give a loaded runner a bounded time to draw the first frame.
    // Report delivery latency separately from the two-second stability check.
    const int timeout = 30;
    double edited = 0;
    while (!freerdp_shall_disconnect_context(ctx) && elapsed() - started < timeout) {
        HANDLE events[MAXIMUM_WAIT_OBJECTS];
        DWORD n = freerdp_get_event_handles(ctx, events, MAXIMUM_WAIT_OBJECTS);
        if (!n || WaitForMultipleObjects(n, events, FALSE, 75) == WAIT_FAILED)
            break;
        if (!freerdp_check_event_handles(ctx))
            break;
        const rdpGdi* g = ctx->gdi;
        if (!g || !g->primary_buffer || g->width != w || g->height != h || g->stride < 4U * w)
            continue;
        const double now = elapsed();
        bad = differences(g, final);
        caret = white(g, w * 17 / 32, h * 9 / 20);
        if (progress != (int)(now - started) / 3) {
            progress = (int)(now - started) / 3;
            printf("%s: %u paints, %d/160 mismatched cells, stroke=%d\n",
                   final ? "scroll/idle" : "first paint", paints, bad, caret);
            if (final && access("idle", F_OK) == 0)
                marker_stats(g);
        }
        if (!final && paints && !bad && caret == 0) {
            FILE* trigger = fopen("scroll", "w");
            if (!trigger) return 1;
            fclose(trigger);
            printf("First paint matched 160/160 at %dx%d after %u paints. Pausing reads for 1.2s.\n",
                   w, h, paints);
            scrolling = now;
            final = 1;
            usleep(1200000);
            continue;
        }
        if (final && !edited && access("idle", F_OK) == 0)
            edited = now;
        if (edited && !stable && now - edited > 5) {
            fprintf(stderr, "Timed out 5s after the final isolated edit\n");
            return 1;
        }
        if (final && !bad && caret == 1 && edited) {
            if (!stable) {
                stable = now;
                struct timespec wall;
                clock_gettime(CLOCK_REALTIME, &wall);
                printf("TRACE client mark unix=%.6f after_idle=%.3f\n", wall.tv_sec + wall.tv_nsec / 1e9, now-edited);
                printf("Final decoded mark after %.2fs since scroll start\n", now - scrolling);
            }
            if (now - stable >= 2) {
                marker_stats(g);
                printf("PASS %dx%d: inverted 160/160 cells + final narrow stroke stable for 2s, "
                       "%u paints, %.2fs since scroll start\n", w, h, paints, now - scrolling);
                return 0;
            }
        } else {
            stable = 0;
        }
    }
    fprintf(stderr, "FAIL expected %dx%d: phase=%d mismatches=%d stroke=%d paints=%u error=0x%08x\n",
            w, h, final, bad, caret, paints, freerdp_get_last_error(ctx));
    return 1;
}

int main(int argc, char** argv) {
    if (argc != 4) return 2;
    setvbuf(stdout, NULL, _IONBF, 0);
    const int w = atoi(argv[2]), h = atoi(argv[3]);
    if (w < 320 || h < 240 || w > 16384 || h > 16384) return 2;
    freerdp* rdp = freerdp_new();
    if (!rdp || !freerdp_context_new(rdp)) return 2;
    rdp->PostConnect = connected;
    rdp->PostDisconnect = gdi_free;
    rdpSettings* s = rdp->context->settings;
    if (!freerdp_settings_set_string(s, FreeRDP_ServerHostname, "127.0.0.1") ||
        !freerdp_settings_set_uint32(s, FreeRDP_ServerPort, (UINT32)atoi(argv[1])) ||
        !freerdp_settings_set_string(s, FreeRDP_Username, "boardtest") ||
        !freerdp_settings_set_string(s, FreeRDP_Password, "loopback-only") ||
        !freerdp_settings_set_uint32(s, FreeRDP_DesktopWidth, (UINT32)w) ||
        !freerdp_settings_set_uint32(s, FreeRDP_DesktopHeight, (UINT32)h) ||
        !freerdp_settings_set_bool(s, FreeRDP_IgnoreCertificate, TRUE) ||
        !freerdp_settings_set_bool(s, FreeRDP_SupportGraphicsPipeline, FALSE) ||
        !freerdp_settings_set_bool(s, FreeRDP_NSCodec, TRUE))
        return 2;
    int result = 1;
    if (freerdp_connect(rdp))
        result = verify(rdp->context, w, h);
    else
        fprintf(stderr, "FreeRDP connect failed: 0x%08x\n", freerdp_get_last_error(rdp->context));
    freerdp_disconnect(rdp);
    freerdp_context_free(rdp);
    freerdp_free(rdp);
    return result;
}
