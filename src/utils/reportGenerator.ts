import {
  AuditLogEntry,
  BackupVerificationState,
  FirmwarePackage,
  HardwareProfile,
  OperationalSwitches,
  PostFlashChecklist,
} from '../types/snowmod';

export interface ExportContext {
  profile: HardwareProfile;
  selectedPackage: FirmwarePackage | null;
  backup: BackupVerificationState;
  switches: OperationalSwitches;
  checklist: PostFlashChecklist;
  logs: AuditLogEntry[];
  flashCompleted: boolean;
  redactSensitive: boolean;
}

export function generateGitHubMarkdownReport(ctx: ExportContext): string {
  const {
    profile,
    selectedPackage,
    backup,
    switches,
    checklist,
    logs,
    flashCompleted,
    redactSensitive,
  } = ctx;

  const timestamp = new Date().toISOString().replace('T', ' ').slice(0, 19);
  const fidMatched = selectedPackage ? selectedPackage.targetFid === profile.fid : false;
  const backupPathDisplay = redactSensitive
    ? backup.filePath.replace(/C:\\Users\\[^\\]+/gi, 'C:\\Users\\<REDACTED>')
    : backup.filePath;

  const recentLogs = logs
    .slice(0, 14)
    .map((l) => `[${l.timestamp}] [${l.stage}/${l.level}] ${l.message}${l.detail ? ` — ${l.detail}` : ''}`)
    .join('\n');

  return `## SnowMod X99 众测反馈报告

- **工具版本**: SnowMod X99 安全助手 MVP (Tauri v2 + Rust 架构)
- **生成时间**: ${timestamp}
- **刷写结果**: ${flashCompleted ? '已完成安全刷写并进入核验阶段' : '仅完成体检/预检（尚未执行刷写）'}

### 1. 硬件体检与 $FID 指纹信息

| 项目 | 读出值 |
| :--- | :--- |
| 主板型号 | ${profile.vendor} ${profile.boardModel} (${profile.pcbRevision}) |
| 主板 $FID 指纹 | \`${profile.fid}\` (Offset \`${profile.fidOffsetHex}\`) |
| 架构拓扑 | ${profile.topology === 'DUAL_SOCKET' ? '双路 Dual Socket' : '单路 Single Socket'} / ${profile.chipset} |
| 原厂 BIOS 版本 | ${profile.biosVersion} |
| SPI Flash 芯片 | ${profile.spiChip} (${(profile.spiSizeBytes / 1048576).toFixed(0)} MB) |
| Intel ME 状态 | ${profile.meVersion} (${profile.meStatus}) |
| 处理器与微码 | ${profile.cpuModel} / ${profile.currentMicrocode} |
| 内存配置 | ${profile.memoryConfig} |
| 操作系统 | ${profile.windowsVersion} |

### 2. 固件匹配与 bak/ 强制备份校验

- **目标固件包**: ${selectedPackage ? `\`${selectedPackage.filename}\` (${selectedPackage.version})` : '未选择'}
- **$FID 锁校验**: ${fidMatched ? `通过 (${profile.fid} == ${selectedPackage?.targetFid})` : `已拦截熔断 (${profile.fid} != ${selectedPackage?.targetFid ?? 'N/A'})`}
- **原厂备份状态**: ${backup.status === 'VERIFIED' ? '已通过双向 SHA-256 校验' : backup.status}
- **备份文件路径**: \`${backupPathDisplay || '尚未创建'}\`
- **原厂备份 SHA-256**: \`${backup.dumpAHash || 'N/A'}\`

### 3. 运维开关配置

- **刷写模式**: \`${switches.flashMode}\`
- **WIN11_MCUPDATE_TOGGLE (鸡血微码开关)**: ${switches.win11McupdateDisabled ? '已禁用系统 mcupdate_GenuineIntel.dll 覆盖（保留 BIOS 鸡血）' : '保留微软默认系统微码'}
- **FPTW64.exe 完整性自检**: ${switches.verifyFptw64BinaryHash ? '已开启' : '关闭'}
- **自动生成回滚脚本**: ${switches.autoGenerateRestoreBat ? '已开启 (bak/restore_orig.bat)' : '关闭'}

### 4. 刷后进系统核验记录

- [${checklist.rebootedCleanly ? 'x' : ' '}] 断电重启并正常进入系统
- [${checklist.microcodeVerified ? 'x' : ' '}] 微码与睿频核对：实测微码 \`${checklist.observedMicrocode || '未填写'}\` / 全核频率 \`${checklist.observedAllCoreClock || '未填写'}\`
- [${checklist.rebarVerified ? 'x' : ' '}] Resizable BAR 状态：\`${checklist.rebarStatus}\`
- [${checklist.fpuStressPassed ? 'x' : ' '}] AIDA64 FPU 烤机 (${checklist.fpuDurationMin} 分钟)：CPU 最高 \`${checklist.cpuMaxTempC ?? '--'} °C\` / VRM 最高 \`${checklist.vrmMaxTempC ?? '--'} °C\` / 封装功耗 \`${checklist.cpuPackagePowerW ?? '--'} W\`
- [${checklist.sleepAndQuadChannelOk ? 'x' : ' '}] S3 睡眠唤醒与多通道内存稳定性通过
- **众测补充备注**: ${checklist.testerNotes.trim() || '无'}

### 5. 关键操作审计日志

\`\`\`text
${recentLogs || '暂无日志'}
\`\`\`
`;
}

export function generateBilibiliCompactReport(ctx: ExportContext): string {
  const { profile, selectedPackage, backup, switches, checklist, flashCompleted } = ctx;
  const rebarLabel =
    checklist.rebarStatus === 'ENABLED'
      ? '已开启'
      : checklist.rebarStatus === 'DISABLED'
        ? '未开启'
        : checklist.rebarStatus === 'UNSUPPORTED_GPU'
          ? '显卡不支持'
          : '待测';

  return `【SnowMod X99 众测打卡】
主板：${profile.vendor} ${profile.boardModel} ($FID: ${profile.fid} | ${profile.topology === 'DUAL_SOCKET' ? '双路' : '单路'})
CPU/内存：${profile.cpuModel} | ${profile.memoryConfig}
刷写固件：${selectedPackage ? `${selectedPackage.filename} (${switches.flashMode})` : '未刷写'} | 状态：${flashCompleted ? '刷写成功' : '预检阶段'}
原厂备份：${backup.status === 'VERIFIED' ? `已双向校验 (${backup.dumpAHash.slice(0, 10)}...)` : '未完成'}
Win11 鸡血开关：${switches.win11McupdateDisabled ? '已禁用系统微码覆盖' : '默认微软微码'}
刷后实测：微码 ${checklist.observedMicrocode || '待测'} | 全核 ${checklist.observedAllCoreClock || '待测'} | ReBAR ${rebarLabel} | FPU ${checklist.fpuDurationMin}min CPU ${checklist.cpuMaxTempC ?? '--'}°C / VRM ${checklist.vrmMaxTempC ?? '--'}°C${checklist.testerNotes.trim() ? `\n补充：${checklist.testerNotes.trim()}` : ''}`;
}

export function downloadTextFile(filename: string, content: string, mimeType = 'text/plain;charset=utf-8') {
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}
