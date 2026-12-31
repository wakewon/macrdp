// Independent decoder adapted from wakewon's clintcan/macrdp#379.
// The Rust tests export codec payloads and copy coordinates before transport.
// No display server, RDP connection or H.264 decoder required.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <freerdp/codec/progressive.h>
#ifdef CHECK_CLEAR
#include <freerdp/codec/clear.h>
#endif

#if FREERDP_MAJOR == 2
#define decode_frame progressive_decompress_ex
#else
#define decode_frame progressive_decompress
#endif

enum { WIDTH = 512, HEIGHT = 320, TILE = 64, SURFACE = 1 };
static BYTE pixels[HEIGHT][WIDTH][4], previous[HEIGHT][WIDTH][4];
static BYTE stream[sizeof(pixels)];

static FILE* open_fixture(const char* path)
{
    FILE* file = fopen(path, "rb");
    if (!file) {
        perror(path);
        exit(1);
    }
    return file;
}

static size_t read_fixture(const char* path, BYTE* data, size_t capacity)
{
    FILE* file = open_fixture(path);
    const size_t bytes = fread(data, 1, capacity, file);
    if (!bytes || fgetc(file) != EOF || ferror(file)) {
        fprintf(stderr, "Invalid or oversized fixture %s\n", path);
        exit(1);
    }
    fclose(file);
    return bytes;
}

static void decode_regions(PROGRESSIVE_CONTEXT* ctx, const char* path, UINT32 frame,
                           const RECTANGLE_16* expected, UINT32 count)
{
    const size_t bytes = read_fixture(path, stream, sizeof(stream));
    REGION16 damage;
    region16_init(&damage);
    memcpy(previous, pixels, sizeof(pixels));
    const INT32 rc = decode_frame(ctx, stream, (UINT32)bytes, &pixels[0][0][0],
                                  PIXEL_FORMAT_BGRA32, WIDTH * 4, 0, 0, &damage, SURFACE, frame);
    UINT32 n = 0;
    const RECTANGLE_16* rects = region16_rects(&damage, &n);
    if (rc < 0 || !rects || n != count) {
        fprintf(stderr, "%s decode rc=%d, got %u damage regions, expected %u\n",
                path, (int)rc, n, count);
        exit(1);
    }
    for (UINT32 i = 0; i < count; ++i) {
        const RECTANGLE_16 r = rects[i], e = expected[i];
        if (r.left != e.left || r.top != e.top || r.right != e.right || r.bottom != e.bottom) {
            fprintf(stderr, "%s unexpected damage [%u,%u)-[%u,%u)\n",
                    path, r.left, r.top, r.right, r.bottom);
            exit(1);
        }
    }
    region16_uninit(&damage);
    for (int y = 0; y < HEIGHT; ++y) {
        for (int x = 0; x < WIDTH; ++x) {
            int changed = 0;
            for (UINT32 i = 0; i < count; ++i) {
                const RECTANGLE_16 r = expected[i];
                changed |= x >= r.left && x < r.right && y >= r.top && y < r.bottom;
            }
            if (!changed && memcmp(previous[y][x], pixels[y][x], 4)) {
                fprintf(stderr, "%s modified an unrelated pixel at %d,%d\n", path, x, y);
                exit(1);
            }
        }
    }
    printf("FreeRDP decoded %s (%zu bytes, regions=%u)\n", path, bytes, n);
}

static void decode(PROGRESSIVE_CONTEXT* ctx, const char* path, UINT32 frame,
                   int left, int top, int right, int bottom)
{
    const RECTANGLE_16 rect = { left, top, right, bottom };
    decode_regions(ctx, path, frame, &rect, 1);
}

// Replay the encoder's ordered full-width surface copies, including overlaps.
// Only the newly exposed strip should arrive as a Progressive payload.
static void apply_copies(const char* path)
{
    FILE* file = open_fixture(path);
    unsigned start, end, to, rows = 0;
    while (fscanf(file, "%5u %5u %5u", &start, &end, &to) == 3) {
        if (start >= end || end > HEIGHT || to > HEIGHT - (end - start)) {
            fprintf(stderr, "Invalid row copy in %s\n", path);
            exit(1);
        }
        memmove(pixels[to], pixels[start], (end - start) * sizeof(pixels[0]));
        rows += end - start;
    }
    if (!feof(file) || ferror(file) || rows != HEIGHT - 13) {
        fprintf(stderr, "Incomplete scroll in %s\n", path);
        exit(1);
    }
    fclose(file);
}

static void check_rows(int scrolled, int sparse)
{
    for (int y = 0; y < HEIGHT; ++y) {
        const int src = y + (scrolled ? 13 : 0);
        const int value = src < HEIGHT ? 32 + src % 192 : 12 + 18 * (src - HEIGHT);
        for (int x = 0; x < WIDTH; ++x) {
            const int mark = sparse && ((x == 9 && y >= 21 && y < 33) ||
                                        (x == 490 && y >= 284 && y < 296));
            for (int c = 0; c < 3; ++c) {
                const int expected = mark ? 0 : value;
                if (abs(pixels[y][x][c] - expected) > 12) {
                    fprintf(stderr, "Unexpected pixel at %d,%d channel %d: %d vs %d\n",
                            x, y, c, pixels[y][x][c], expected);
                    exit(1);
                }
            }
        }
    }
}

#ifdef CHECK_CLEAR
static void check_repairs(void)
{
    enum { W = 613, H = 337 };
    static BYTE image[W * H * 4], expected[sizeof(image)];
    if (read_fixture("before.bgra", image, sizeof(image)) != sizeof(image) ||
        read_fixture("after.bgra", expected, sizeof(expected)) != sizeof(expected)) {
        fprintf(stderr, "Wrong overlay dimensions\n");
        exit(1);
    }
    FILE* file = open_fixture("repairs.txt");
    CLEAR_CONTEXT* ctx = clear_context_new(FALSE);
    unsigned left, top, right, bottom, count = 0;
    while (fscanf(file, "%5u %5u %5u %5u", &left, &top, &right, &bottom) == 4) {
        char path[48];
        snprintf(path, sizeof(path), "repair-%u.clear", count);
        const size_t bytes = read_fixture(path, stream, sizeof(stream));
        if (!ctx || left >= right || right > W || top >= bottom || bottom > H ||
            bytes < 2 || stream[1] != (BYTE)(254 + count) ||
            clear_decompress(ctx, stream, (UINT32)bytes, right - left, bottom - top,
                             image, PIXEL_FORMAT_BGRA32, W * 4, left, top, W, H, NULL) < 0) {
            fprintf(stderr, "Invalid ClearCodec repair %s\n", path);
            exit(1);
        }
        ++count;
    }
    if (!feof(file) || ferror(file) || count < 3 || memcmp(image, expected, sizeof(image))) {
        fprintf(stderr, "ClearCodec repairs did not reproduce the overlay\n");
        exit(1);
    }
    fclose(file);
    clear_context_free(ctx);
    printf("FreeRDP reconstructed %u lossless repairs across sequence wrap\n", count);
}
#endif

int main(void)
{
    PROGRESSIVE_CONTEXT* ctx = progressive_context_new(FALSE);
    if (!ctx || progressive_create_surface_context(ctx, SURFACE, WIDTH, HEIGHT) < 0) {
        fprintf(stderr, "Cannot create FreeRDP Progressive surface\n");
        return 1;
    }
    decode(ctx, "panel.rfx", 1, 0, 0, WIDTH, HEIGHT);
    // Wavelet quantization is lossy. Check every tile, so a blank region
    // cannot hide in a good average across the desktop.
    int error[HEIGHT / TILE][WIDTH / TILE] = {0};
    for (int y = 0; y < HEIGHT; ++y) {
        for (int x = 0; x < WIDTH; ++x) {
            const int ink = x >= 32 && x < 450 && y % 24 < 12 && x % 9 < 5;
            const int expected = ink ? 40 : 230 + y / 16;
            for (int c = 0; c < 3; ++c)
                error[y / TILE][x / TILE] += abs(pixels[y][x][c] - expected);
        }
    }
    int worst = 0;
    for (int row = 0; row < HEIGHT / TILE; ++row)
        for (int col = 0; col < WIDTH / TILE; ++col)
            if (error[row][col] > worst)
                worst = error[row][col];
    const double mae = worst / (3.0 * TILE * TILE);
    printf("Worst tile mean absolute channel error %.2f / 255\n", mae);
    if (mae > 12.0)
        return 1;

    decode(ctx, "caret.rfx", 2, 448, 0, 512, 64);
    for (int y = 24; y < 38; ++y) {
        for (int c = 0; c < 3; ++c) {
            if (previous[y][451][c] < 180 || pixels[y][451][c] > 60 || pixels[y][452][c] < 180) {
                fprintf(stderr, "Missing or blurred caret at y=%d\n", y);
                return 1;
            }
        }
    }
    decode(ctx, "swatch.rfx", 3, 0, 256, 64, 320);
    const int expected_bgr[] = {37, 112, 225};
    for (int y = 256; y < 320; ++y)
        for (int x = 0; x < 64; ++x)
            for (int c = 0; c < 3; ++c)
                if (abs(pixels[y][x][c] - expected_bgr[c]) > 5) {
                    fprintf(stderr, "Unexpected swatch pixel at %d,%d channel %d\n", x, y, c);
                    return 1;
                }
    decode(ctx, "rows.rfx", 4, 0, 0, WIDTH, HEIGHT);
    check_rows(0, 0);
    apply_copies("up.rows");
    decode(ctx, "up.rfx", 5, 0, HEIGHT - 13, WIDTH, HEIGHT);
    check_rows(1, 0);
    apply_copies("down.rows");
    decode(ctx, "down.rfx", 6, 0, 0, WIDTH, 13);
    check_rows(0, 0);
    const RECTANGLE_16 marks[] = { { 0, 0, TILE, TILE }, { 448, 256, WIDTH, HEIGHT } };
    decode_regions(ctx, "sparse.rfx", 7, marks, 2);
    check_rows(0, 1);
    progressive_context_free(ctx);
#ifdef CHECK_CLEAR
    check_repairs();
#endif
    return 0;
}
