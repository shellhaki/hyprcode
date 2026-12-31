#include <CoreGraphics/CoreGraphics.h>
#include <string.h>

// Walk resolved objects, including escaped names, indirect references and stream dictionaries.
typedef struct {
    CFMutableSetRef seen;
    size_t remaining;
    size_t pixels;
} Budget;

static bool inspect(CGPDFObjectRef object, Budget *budget, unsigned depth);

static bool dictionary(CGPDFDictionaryRef dict, Budget *budget, unsigned depth) {
    if (!dict) return false;
    if (CFSetContainsValue(budget->seen, dict)) return true;
    CFSetAddValue(budget->seen, dict);
    __block bool safe = true;
    CGPDFDictionaryApplyBlock(dict, ^bool(const char *key, CGPDFObjectRef value, void *info __attribute__((unused))) {
        // CGContextDrawPDFPage draws page content only: it never follows, runs or shows these.
        static const char *ignored[] = {
            "Annots", "OpenAction", "AA", "A", "AcroForm", "Names", "Dests", "Outlines", "Threads",
            "StructTreeRoot", "StructParents", "Metadata", "PieceInfo", "AF", "Collection", "Parent"
        };
        for (size_t i = 0; i < sizeof(ignored)/sizeof(*ignored); i++) {
            if (!strcmp(key, ignored[i])) return true;
        }
        // Page content that lives in another file.
        if (!strcmp(key, "FFilter") || !strcmp(key, "Ref") || !strcmp(key, "OPI")) return safe = false;
        return safe = inspect(value, budget, depth + 1);
    }, NULL);
    return safe;
}

// JBIG2 and JPEG 2000 are left out: rare in documents, and their decoders have a bad history.
static bool filter(const char *name) {
    static const char *known[] = {
        "FlateDecode", "DCTDecode", "LZWDecode", "ASCII85Decode", "ASCIIHexDecode",
        "RunLengthDecode", "CCITTFaxDecode"
    };
    for (size_t i = 0; i < sizeof(known)/sizeof(*known); i++) {
        if (!strcmp(name, known[i])) return true;
    }
    return false;
}

static bool filters(CGPDFDictionaryRef dict) {
    const char *name;
    CGPDFArrayRef list;
    if (!CGPDFDictionaryGetObject(dict, "Filter", NULL)) return true;
    if (CGPDFDictionaryGetName(dict, "Filter", &name)) return filter(name);
    if (!CGPDFDictionaryGetArray(dict, "Filter", &list)) return false;
    for (size_t i = 0; i < CGPDFArrayGetCount(list); i++) {
        if (!CGPDFArrayGetName(list, i, &name) || !filter(name)) return false;
    }
    return true;
}

static bool inspect(CGPDFObjectRef object, Budget *budget, unsigned depth) {
    if (!object || depth > 64 || !budget->remaining) return false;
    budget->remaining--;
    CGPDFObjectType type = CGPDFObjectGetType(object);
    CGPDFDictionaryRef dict;
    CGPDFArrayRef array;
    CGPDFStreamRef stream;
    const char *name;
    switch (type) {
        case kCGPDFObjectTypeArray:
            if (!CGPDFObjectGetValue(object, type, &array)) return false;
            for (size_t i = 0; i < CGPDFArrayGetCount(array); ++i) {
                CGPDFObjectRef item;
                if (!CGPDFArrayGetObject(array, i, &item) || !inspect(item, budget, depth+1)) return false;
            }
            return true;
        case kCGPDFObjectTypeDictionary:
            return CGPDFObjectGetValue(object, type, &dict) && dictionary(dict, budget, depth);
        case kCGPDFObjectTypeStream: {
            if (!CGPDFObjectGetValue(object, type, &stream)) return false;
            dict = CGPDFStreamGetDictionary(stream);
            if (!dict) return false;
            CGPDFObjectRef file;
            if (CGPDFDictionaryGetObject(dict, "F", &file) || !filters(dict)) return false;
            if (CGPDFDictionaryGetName(dict, "Subtype", &name) && !strcmp(name, "Image")) {
                CGPDFInteger w, h;
                if (!CGPDFDictionaryGetInteger(dict, "Width", &w) ||
                    !CGPDFDictionaryGetInteger(dict, "Height", &h) ||
                    w <= 0 || h <= 0 || w > 64000000 / h || (size_t)w > budget->pixels / h) return false;
                budget->pixels -= w*h;
            }
            return dictionary(dict, budget, depth);
        }
        default:
            return true;
    }
}

// Draw page content only. No viewer, annotations, action dispatcher or URL provider.
static int render(CGPDFDocumentRef doc, size_t index, uint8_t *pixels, size_t capacity,
                  size_t *width, size_t *height) {
    if (CGPDFDocumentIsEncrypted(doc)) return -2;
    Budget budget = {CFSetCreateMutable(NULL, 0, NULL), 2000000, 2000000000};
    bool safe = dictionary(CGPDFDocumentGetCatalog(doc), &budget, 0);
    CFRelease(budget.seen);
    if (!safe) return -3;

    size_t count = CGPDFDocumentGetNumberOfPages(doc);
    if (index >= count || count > 10000) return -1;
    CGPDFPageRef page = CGPDFDocumentGetPage(doc, index + 1);
    if (!page) return -1;
    CGRect box = CGRectIntersection(CGPDFPageGetBoxRect(page, kCGPDFCropBox),
                                    CGPDFPageGetBoxRect(page, kCGPDFMediaBox));
    double w = box.size.width, h = box.size.height;
    if (CGPDFPageGetRotationAngle(page) % 180) { w = box.size.height; h = box.size.width; }
    if (!(w >= 1 && h >= 1 && w <= 100000 && h <= 100000)) return -1;
    double scale = fmin(2048./w, 3072./h);
    *width = round(w*scale);
    *height = round(h*scale);
    if (!*width || !*height || *width * *height * 4 > capacity) return -1;
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGContextRef ctx = CGBitmapContextCreate(pixels, *width, *height, 8, *width*4, rgb,
        kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
    CGColorSpaceRelease(rgb);
    if (!ctx) return -1;
    CGContextScaleCTM(ctx, scale, scale);
    CGRect target = CGRectMake(0, 0, w, h);
    CGContextConcatCTM(ctx, CGPDFPageGetDrawingTransform(page, kCGPDFCropBox, target, 0, true));
    CGContextDrawPDFPage(ctx, page);
    CGContextRelease(ctx);
    return (int)count;
}

int hypr_pdf_page(const void *bytes, size_t length, size_t index, uint8_t *pixels,
                  size_t capacity, size_t *width, size_t *height) {
    CGDataProviderRef provider = CGDataProviderCreateWithData(NULL, bytes, length, NULL);
    if (!provider) return -1;
    CGPDFDocumentRef doc = CGPDFDocumentCreateWithProvider(provider);
    CGDataProviderRelease(provider);
    if (!doc) return -1;
    int result = render(doc, index, pixels, capacity, width, height);
    CGPDFDocumentRelease(doc);
    return result;
}
