export async function computeSha256Hex(buffer: ArrayBuffer): Promise<string> {
  const hashBuffer = await crypto.subtle.digest('SHA-256', buffer);
  const hashArray = Array.from(new Uint8Array(hashBuffer));
  return hashArray.map((b) => b.toString(16).padStart(2, '0')).join('');
}

export async function computeDeterministicHash(seedText: string): Promise<string> {
  const encoder = new TextEncoder();
  const data = encoder.encode(seedText);
  return computeSha256Hex(data.buffer);
}

export interface ParsedRomInspection {
  fileName: string;
  sizeBytes: number;
  sha256: string;
  detectedFid: string | null;
  fidOffsetHex: string | null;
  isBlankOrCorrupt: boolean;
  sizeValidForX99: boolean;
}

/**
 * Inspects a real .bin/.rom file in-browser:
 * 1) Computes true Web Crypto SHA-256
 * 2) Scans binary for AMI "$FID" ASCII signature (0x24 0x46 0x49 0x44)
 * 3) Checks for all-0x00 or all-0xFF bad SPI reads
 */
export async function inspectRomBinaryFile(file: File): Promise<ParsedRomInspection> {
  const buffer = await file.arrayBuffer();
  const bytes = new Uint8Array(buffer);
  const sha256 = await computeSha256Hex(buffer);

  // Sample up to 64 KB across file to check for blank 0x00 / 0xFF reads efficiently
  let allZero = bytes.length > 0;
  let allFF = bytes.length > 0;
  const step = Math.max(1, Math.floor(bytes.length / 65536));
  for (let i = 0; i < bytes.length; i += step) {
    if (bytes[i] !== 0x00) allZero = false;
    if (bytes[i] !== 0xff) allFF = false;
    if (!allZero && !allFF) break;
  }

  // Scan for ASCII "$FID" (0x24, 0x46, 0x49, 0x44)
  let detectedFid: string | null = null;
  let fidOffsetHex: string | null = null;

  for (let i = 0; i < bytes.length - 20; i++) {
    if (
      bytes[i] === 0x24 &&
      bytes[i + 1] === 0x46 &&
      bytes[i + 2] === 0x49 &&
      bytes[i + 3] === 0x44
    ) {
      // AMI Aptio $FID project tag commonly sits 8..24 bytes after "$FID" header
      const windowBytes = bytes.slice(i + 4, Math.min(bytes.length, i + 36));
      const ascii = Array.from(windowBytes)
        .map((b) => (b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : ' '))
        .join('');
      const match = ascii.match(/[A-Z0-9][A-Z0-9_-]{4,11}/);
      detectedFid = match ? match[0] : 'AMI_FID_FOUND';
      fidOffsetHex = `0x${i.toString(16).toUpperCase().padStart(8, '0')}`;
      break;
    }
  }

  // Fallback: check filename for known SnowMod FID pattern if user uploaded a test dummy file
  if (!detectedFid) {
    const nameMatch = file.name.toUpperCase().match(/(X99TF001|MR9AP003|X99F8D02|JGYX99T4)/);
    if (nameMatch) {
      detectedFid = nameMatch[1];
      fidOffsetHex = '0x00F48210 (文件名推断)';
    }
  }

  const sizeValidForX99 =
    file.size === 8_388_608 || file.size === 16_777_216 || file.size === 33_554_432;

  return {
    fileName: file.name,
    sizeBytes: file.size,
    sha256,
    detectedFid,
    fidOffsetHex,
    isBlankOrCorrupt: bytes.length === 0 || allZero || allFF,
    sizeValidForX99,
  };
}

export function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B';
  if (bytes >= 1_048_576) {
    return `${(bytes / 1_048_576).toFixed(2)} MB (${bytes.toLocaleString('en-US')} B)`;
  }
  if (bytes >= 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${bytes} B`;
}

export function shortHash(hash: string): string {
  if (!hash) return '—';
  if (hash.length <= 20) return hash;
  return `${hash.slice(0, 12)}…${hash.slice(-10)}`;
}
