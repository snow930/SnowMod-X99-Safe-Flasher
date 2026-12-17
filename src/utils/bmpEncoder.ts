/**
 * Pure browser helpers for the SnowMod boot Logo editor.
 *
 * Exports:
 *  - fit/letterbox drawing into a canvas
 *  - 8-bit grayscale extraction (with dark-noise -> pure black snapping)
 *  - 8-bit grayscale and 24-bit truecolor uncompressed bottom-up BMP encoders
 *  - binary -> Base64 conversion
 *  - composed payload builder for both SnowModGopLogoDxe (`gray492x400`)
 *    and AMI static Logo.bmp (`bmp`) replacement commands.
 */

export type LogoFitMode = 'contain' | 'cover' | 'stretch';
export type LogoColorMode = 'gray8' | 'rgb24';

export interface Rgb24LogoSource {
  width: number;
  height: number;
  // Top-to-bottom RGB triples, 3 bytes per pixel.
  rgb: Uint8Array;
}

export interface EncodedLogoPayload {
  mode: 'gop' | 'static';
  width: number;
  height: number;
  bpp: 8 | 24;
  payloadKind: 'gray492x400' | 'bmp';
  payloadBytes: Uint8Array;
  payloadBase64: string;
}

export function clampBlackThreshold(value: number): number {
  if (!Number.isFinite(value)) return 10;
  return Math.max(0, Math.min(30, Math.round(value)));
}

/** Clamp to backend BMP bounds (64..1920) and align width up to a multiple of 4. */
export function alignBmpWidth(value: number): number {
  const n = Number.isFinite(value) ? Math.round(value) : 800;
  const clamped = Math.max(64, Math.min(1920, n));
  return Math.min(1920, Math.ceil(clamped / 4) * 4);
}

/** Clamp to backend BMP bounds (64..1200). */
export function clampBmpHeight(value: number): number {
  const n = Number.isFinite(value) ? Math.round(value) : 600;
  return Math.max(64, Math.min(1200, n));
}

/** Draw an image into a black canvas using contain / cover / stretch fitting. */
export function drawFittedImage(
  ctx: CanvasRenderingContext2D,
  image: CanvasImageSource,
  width: number,
  height: number,
  fit: LogoFitMode
): void {
  const iw =
    (image as HTMLImageElement).naturalWidth ||
    (image as HTMLImageElement).width ||
    (image as ImageBitmap).width ||
    0;
  const ih =
    (image as HTMLImageElement).naturalHeight ||
    (image as HTMLImageElement).height ||
    (image as ImageBitmap).height ||
    0;
  ctx.save();
  ctx.fillStyle = '#000000';
  ctx.fillRect(0, 0, width, height);
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = 'high';
  if (iw <= 0 || ih <= 0) {
    ctx.restore();
    return;
  }
  if (fit === 'stretch') {
    ctx.drawImage(image, 0, 0, width, height);
    ctx.restore();
    return;
  }
  const scale =
    fit === 'cover' ? Math.max(width / iw, height / ih) : Math.min(width / iw, height / ih);
  const dw = Math.max(1, Math.round(iw * scale));
  const dh = Math.max(1, Math.round(ih * scale));
  const dx = Math.floor((width - dw) / 2);
  const dy = Math.floor((height - dh) / 2);
  ctx.drawImage(image, dx, dy, dw, dh);
  ctx.restore();
}

/**
 * Extract 8-bit grayscale pixels (top-to-bottom) from canvas ImageData.
 * Luma `gray <= blackThreshold` is snapped to pure black (0) so JPEG/BMP
 * compression noise on black-background logos becomes clean 0.
 */
export function extractGray8(imageData: ImageData, blackThreshold: number): Uint8Array {
  const { width, height, data } = imageData;
  const threshold = clampBlackThreshold(blackThreshold);
  const out = new Uint8Array(width * height);
  for (let p = 0, i = 0; p < out.length; p += 1, i += 4) {
    const r = data[i];
    const g = data[i + 1];
    const b = data[i + 2];
    let gray = Math.round(0.299 * r + 0.587 * g + 0.114 * b);
    if (gray <= threshold) gray = 0;
    out[p] = gray;
  }
  return out;
}

/**
 * Extract top-to-bottom 24-bit RGB triples from canvas ImageData.
 * Near-black pixels (luma <= threshold) are snapped to pure black.
 */
export function extractRgb24(imageData: ImageData, blackThreshold: number): Rgb24LogoSource {
  const { width, height, data } = imageData;
  const threshold = clampBlackThreshold(blackThreshold);
  const rgb = new Uint8Array(width * height * 3);
  for (let p = 0, i = 0, o = 0; p < width * height; p += 1, i += 4, o += 3) {
    const r = data[i];
    const g = data[i + 1];
    const b = data[i + 2];
    const gray = Math.round(0.299 * r + 0.587 * g + 0.114 * b);
    if (gray <= threshold) {
      rgb[o] = 0;
      rgb[o + 1] = 0;
      rgb[o + 2] = 0;
    } else {
      rgb[o] = r;
      rgb[o + 1] = g;
      rgb[o + 2] = b;
    }
  }
  return { width, height, rgb };
}

/**
 * Encode an 8-bit grayscale image as an uncompressed bottom-up BMP with a
 * 256-entry grayscale palette. `gray` is top-to-bottom, `width * height` bytes.
 */
export function encodeBmp8Gray(width: number, height: number, gray: Uint8Array): Uint8Array {
  if (width <= 0 || height <= 0) throw new Error('BMP 尺寸必须为正数');
  if (gray.length !== width * height) {
    throw new Error(`8 位灰度像素数量不匹配: ${gray.length} != ${width * height}`);
  }
  const rowStride = Math.ceil(width / 4) * 4;
  const pixelOffset = 14 + 40 + 256 * 4;
  const pixelBytes = rowStride * height;
  const fileSize = pixelOffset + pixelBytes;
  const bmp = new Uint8Array(fileSize);
  const view = new DataView(bmp.buffer);

  // BITMAPFILEHEADER (14 bytes)
  bmp[0] = 0x42; // 'B'
  bmp[1] = 0x4d; // 'M'
  view.setUint32(2, fileSize, true);
  view.setUint32(6, 0, true);
  view.setUint32(10, pixelOffset, true);

  // BITMAPINFOHEADER (40 bytes)
  view.setUint32(14, 40, true);
  view.setInt32(18, width, true);
  view.setInt32(22, height, true); // positive => bottom-up
  view.setUint16(26, 1, true); // planes
  view.setUint16(28, 8, true); // bits per pixel
  view.setUint32(30, 0, true); // BI_RGB, uncompressed
  view.setUint32(34, pixelBytes, true);
  view.setInt32(38, 2835, true); // ~72 DPI
  view.setInt32(42, 2835, true);
  view.setUint32(46, 256, true); // palette entries used
  view.setUint32(50, 0, true);

  // Grayscale palette (BGRA, 256 entries)
  for (let i = 0; i < 256; i += 1) {
    const o = 54 + i * 4;
    bmp[o] = i;
    bmp[o + 1] = i;
    bmp[o + 2] = i;
    bmp[o + 3] = 0;
  }

  // Bottom-up pixel rows: BMP row 0 == source last row.
  for (let y = 0; y < height; y += 1) {
    const srcRow = height - 1 - y;
    const dstOff = pixelOffset + y * rowStride;
    bmp.set(gray.subarray(srcRow * width, (srcRow + 1) * width), dstOff);
  }
  return bmp;
}

/**
 * Encode a 24-bit truecolor image as an uncompressed bottom-up BMP (BI_RGB).
 * `rgb` is top-to-bottom RGB triples, `width * height * 3` bytes.
 */
export function encodeBmp24(width: number, height: number, rgb: Uint8Array): Uint8Array {
  if (width <= 0 || height <= 0) throw new Error('BMP 尺寸必须为正数');
  if (rgb.length !== width * height * 3) {
    throw new Error(`24 位真彩色像素数量不匹配: ${rgb.length} != ${width * height * 3}`);
  }
  const rowStride = Math.ceil((width * 3) / 4) * 4;
  const pixelOffset = 14 + 40;
  const pixelBytes = rowStride * height;
  const fileSize = pixelOffset + pixelBytes;
  const bmp = new Uint8Array(fileSize);
  const view = new DataView(bmp.buffer);

  bmp[0] = 0x42;
  bmp[1] = 0x4d;
  view.setUint32(2, fileSize, true);
  view.setUint32(6, 0, true);
  view.setUint32(10, pixelOffset, true);

  view.setUint32(14, 40, true);
  view.setInt32(18, width, true);
  view.setInt32(22, height, true); // bottom-up
  view.setUint16(26, 1, true);
  view.setUint16(28, 24, true);
  view.setUint32(30, 0, true); // BI_RGB
  view.setUint32(34, pixelBytes, true);
  view.setInt32(38, 2835, true);
  view.setInt32(42, 2835, true);
  view.setUint32(46, 0, true);
  view.setUint32(50, 0, true);

  // Bottom-up rows with BGR byte order.
  for (let y = 0; y < height; y += 1) {
    const srcRow = height - 1 - y;
    const dstOff = pixelOffset + y * rowStride;
    for (let x = 0; x < width; x += 1) {
      const s = (srcRow * width + x) * 3;
      const d = dstOff + x * 3;
      bmp[d] = rgb[s + 2];
      bmp[d + 1] = rgb[s + 1];
      bmp[d + 2] = rgb[s];
    }
  }
  return bmp;
}

/** Convert bytes to standard Base64 without call-stack overflow on large buffers. */
export function bytesToBase64(bytes: Uint8Array): string {
  const chunkSize = 0x4000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, Math.min(i + chunkSize, bytes.length));
    binary += String.fromCharCode(...slice);
  }
  return btoa(binary);
}

/**
 * Build the payload expected by `replace_bios_logo`.
 * - GOP mode: canvas must be 492x400; payloadKind="gray492x400" raw top-to-bottom gray.
 * - Static mode: payloadKind="bmp"; 8-bit grayscale or 24-bit truecolor BMP.
 */
export function buildLogoPayloadFromCanvas(
  canvas: HTMLCanvasElement,
  options:
    | { mode: 'gop'; blackThreshold: number }
    | { mode: 'static'; colorMode: LogoColorMode; blackThreshold: number }
): EncodedLogoPayload {
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('无法获取 Canvas 2D 上下文');
  const width = canvas.width;
  const height = canvas.height;
  const imageData = ctx.getImageData(0, 0, width, height);

  if (options.mode === 'gop') {
    if (width !== 492 || height !== 400) {
      throw new Error(`SnowModGopLogoDxe 母版必须为 492×400，当前为 ${width}×${height}`);
    }
    const gray = extractGray8(imageData, options.blackThreshold);
    return {
      mode: 'gop',
      width,
      height,
      bpp: 8,
      payloadKind: 'gray492x400',
      payloadBytes: gray,
      payloadBase64: bytesToBase64(gray),
    };
  }

  if (options.colorMode === 'gray8') {
    const gray = extractGray8(imageData, options.blackThreshold);
    const bmp = encodeBmp8Gray(width, height, gray);
    return {
      mode: 'static',
      width,
      height,
      bpp: 8,
      payloadKind: 'bmp',
      payloadBytes: bmp,
      payloadBase64: bytesToBase64(bmp),
    };
  }

  const src = extractRgb24(imageData, options.blackThreshold);
  const bmp = encodeBmp24(width, height, src.rgb);
  return {
    mode: 'static',
    width,
    height,
    bpp: 24,
    payloadKind: 'bmp',
    payloadBytes: bmp,
    payloadBase64: bytesToBase64(bmp),
  };
}
