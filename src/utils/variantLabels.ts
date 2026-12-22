import type { ManifestVariant, PresetRecommendation } from '../types/session';

export interface VariantBadge {
  text: string;
  tone: 'blue' | 'emerald' | 'amber' | 'slate';
}

export interface VariantDisplay {
  variant: ManifestVariant;
  group: 'bios_8m' | 'full_16m';
  title: string;
  hint: string;
  badges: VariantBadge[];
  sortKey: number;
  isDefault: boolean;
  isRecommendedForMachine: boolean;
}

export interface VariantGroup {
  key: 'bios_8m' | 'full_16m';
  title: string;
  subtitle: string;
  items: VariantDisplay[];
}

function classifyVariant(
  variant: ManifestVariant,
  hasNative: boolean,
  hasEnglish: boolean,
  recommendation?: PresetRecommendation | null
): VariantDisplay {
  const name = variant.name;
  const isFullRom =
    variant.role === 'full_rom' || variant.size > 8_388_608 || /\.rom$/i.test(name);
  const group: VariantDisplay['group'] = isFullRom ? 'full_16m' : 'bios_8m';
  const isDefault =
    variant.role === 'bios_8m_default' || /_DEF(?=[._]|$)/i.test(name);
  const isEnglish = /EN(?=[._]|$)/i.test(name);
  const isChinese = /ZH(?=[._]|$)|CN(?=[._]|$)/i.test(name);
  const isNative = /_NATIVE(?=[._]|$)/i.test(name);

  const titleParts: string[] = [isFullRom ? '16M 整片' : '8M'];
  if (isEnglish) {
    titleParts.push('纯英文');
  } else if (hasEnglish && isChinese) {
    titleParts.push('中英双语');
  }
  if (isNative) {
    titleParts.push('原生 ReBAR');
  } else if (hasNative) {
    titleParts.push('ReBarDxe');
  }
  titleParts.push(isDefault ? '原厂兼容预设' : '甜点预设');
  const title =
    titleParts.length === 2 ? `${titleParts[0]} ${titleParts[1]}` : titleParts.join(' · ');

  let hint: string;
  if (isEnglish && !isDefault) {
    hint = '纯英文界面 · 关 CSM、开 Above 4G / ReBAR 甜点调优';
  } else if (isEnglish && isDefault) {
    hint = '纯英文界面 · 开 CSM、关 4G / ReBAR（老显卡安全）';
  } else if (isNative && !isDefault) {
    hint = '原生 PciBus ReBAR（清 CMOS 免工具生效）· 现代显卡首选';
  } else if (isNative && isDefault) {
    hint = '原生 ReBAR 镜像 + 原厂默认（开 CSM，老显卡 / 无 GOP 卡安全）';
  } else if (hasNative && !isDefault) {
    hint = 'ReBarDxe 方案（进系统运行 ReBarState）· 甜点默认调优';
  } else if (hasNative && isDefault) {
    hint = 'ReBarDxe 方案 + 原厂默认（开 CSM，老显卡安全）';
  } else if (!isDefault) {
    hint = '关 CSM · 开 Above 4G / ReBAR · 现代 UEFI 显卡推荐';
  } else {
    hint = '开 CSM · 关 Above 4G / ReBAR · 老显卡 / 无 GOP 卡防黑屏';
  }

  const recPreset = recommendation?.recommendedPreset;
  const badges: VariantBadge[] = [];
  let isRecommendedForMachine = false;

  if (!isFullRom) {
    if (recPreset === 'DEF') {
      const isPrimaryDef = hasNative ? isNative && isDefault : isDefault;
      if (isPrimaryDef && !isEnglish) {
        badges.push({ text: '本机推荐', tone: 'emerald' });
        isRecommendedForMachine = true;
      } else if (!isDefault) {
        badges.push({ text: '需 UEFI/GOP', tone: 'amber' });
      }
    } else if (recPreset === 'SWEET') {
      const isPrimarySweet = hasNative
        ? isNative && !isDefault
        : variant.role === 'bios_8m_primary' || !isDefault;
      if (isPrimarySweet && !isEnglish) {
        badges.push({
          text: hasNative ? '本机推荐 · 免工具 ReBAR' : '本机推荐',
          tone: 'emerald',
        });
        isRecommendedForMachine = true;
      }
    } else {
      if (hasNative) {
        if (isNative && !isDefault) {
          badges.push({ text: '推荐 · 免工具 ReBAR', tone: 'emerald' });
        }
      } else if (variant.role === 'bios_8m_primary') {
        badges.push({ text: '推荐', tone: 'emerald' });
      }
    }
  }
  if (isEnglish) {
    badges.push({ text: '纯英文 EN', tone: 'slate' });
  } else if (isChinese) {
    badges.push({ text: '中英双语 ZH', tone: 'blue' });
  }
  if (isDefault) {
    badges.push({ text: '老显卡兼容', tone: 'amber' });
  }
  if (isFullRom) {
    badges.push({ text: '编程器 / FULL', tone: 'slate' });
  }

  const langRank = isEnglish ? 100 : 0;
  const rebarRank = hasNative ? (isNative ? 0 : 20) : 0;
  const presetRank =
    recPreset === 'DEF' ? (isDefault ? 0 : 10) : isDefault ? 10 : 0;

  return {
    variant,
    group,
    title,
    hint,
    badges,
    sortKey: langRank + rebarRank + presetRank,
    isDefault,
    isRecommendedForMachine,
  };
}

export function groupBoardVariants(
  variants: ManifestVariant[],
  recommendation?: PresetRecommendation | null
): VariantGroup[] {
  const hasNative = variants.some((v) => /_NATIVE(?=[._]|$)/i.test(v.name));
  const hasEnglish = variants.some((v) => /EN(?=[._]|$)/i.test(v.name));

  const items = variants
    .map((v) => classifyVariant(v, hasNative, hasEnglish, recommendation))
    .sort((a, b) => a.sortKey - b.sortKey || a.variant.name.localeCompare(b.variant.name));

  const bios8m = items.filter((item) => item.group === 'bios_8m');
  const full16m = items.filter((item) => item.group === 'full_16m');

  const groups: VariantGroup[] = [];
  if (bios8m.length > 0) {
    groups.push({
      key: 'bios_8m',
      title: '8M BIOS 区镜像（日常推荐）',
      subtitle: '配合 BIOS_ONLY 模式刷写，保留原机 ME 与网卡 MAC 地址',
      items: bios8m,
    });
  }
  if (full16m.length > 0) {
    groups.push({
      key: 'full_16m',
      title: '16M 整片镜像（编程器 / FULL 专用）',
      subtitle: '包含 IFD / ME / BIOS 完整 16 MB，仅编程器救砖或确认无 ME 锁时使用',
      items: full16m,
    });
  }
  return groups;
}
