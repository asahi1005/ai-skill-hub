import { invoke, isTauri } from '@tauri-apps/api/core'
import type { ImportableSkill } from './skillImports'

export const isDesktop = isTauri

export function displayPath(path: string): string {
  const display = path.replace(/^\\\\\?\\UNC\\/i, '\\\\').replace(/^\\\\\?\\(?=[A-Za-z]:\\)/, '')
  return /^(?:[A-Za-z]:[\\/]|\\\\)/.test(display) ? display.replaceAll('/', '\\') : display
}

export const platformNames = {
  codex: 'Codex',
  'claude-code': 'Claude Code',
  'gemini-cli': 'Gemini CLI',
} as const

export type Platform = keyof typeof platformNames

export interface DesktopSkill extends ImportableSkill {
  localFolder?: string
  catalogId?: number
  previewId?: string
  commit?: string
  fileCount?: number
  activeVersionId?: number
  organization?: SkillOrganization
}

export type StaticScanRule =
  | 'program-file' | 'script-file' | 'process-launch' | 'dynamic-code'
  | 'credential-file' | 'private-key-material' | 'credential-assignment'
  | 'instruction-override' | 'internal-disclosure'
  | 'declared-file-read' | 'declared-file-write' | 'declared-network' | 'declared-shell' | 'declared-other-tool'
  | 'inferred-file-read' | 'inferred-file-write' | 'inferred-network' | 'inferred-shell'

export interface StaticScanReport {
  version: number | null
  files: number
  textScanned: number
  findings: { rule: StaticScanRule; path: string; line: number | null }[]
  truncated: boolean
}

export interface SkillOrganization {
  revision: number
  favorite: boolean
  tags: string[]
  requirements: string[]
}

export interface DependencyIssue {
  kind: 'missing' | 'ambiguous' | 'cycle'
  path: string[]
}

export interface TargetRequest {
  platform: Platform
  scope: 'user' | 'workspace'
  workspace?: string
}

export interface TargetView {
  path: string
  state: 'enabled' | 'disabled' | null
  external: boolean
  backups: { id: string; createdAt: number; fromUninstall: boolean }[]
}

export type ManageRequest =
  | { kind: 'uninstall' }
  | { kind: 'restore'; backup: string }

export type SyncRequest = Pick<TargetRequest, 'scope' | 'workspace'> & { platforms: Platform[] }

export interface SyncTarget {
  platform: Platform
  path: string
  status: 'ready' | 'current' | 'disabled' | 'conflict' | 'blocked' | 'installed'
  detail: string | null
}

export interface SyncPreview {
  previewId: string
  targets: SyncTarget[]
}

export interface ProfileSelection {
  skillIds: number[]
  platforms: Platform[]
  scope: TargetRequest['scope']
  workspace: string | null
}

export interface WorkProfile {
  id: number
  revision: number
  name: string
  selection: ProfileSelection
}

export interface ProfileSkill {
  skillId: number
  name: string
  targets: SyncTarget[]
  issue: string | null
}

export interface VersionHistory {
  activeId: number | null
  versions: { id: number; commit: string | null; createdAt: number; fileCount: number }[]
}

export interface CompatibilityPreview {
  version: number
  name: string
  issues: { path: string; message: string; blocksExport: boolean }[]
  changes: string[]
  convertedManifest: string | null
}

export interface SecurityDiff {
  files: { path: string; change: 'added' | 'removed' | 'modified'; executableChanged: boolean }[]
  fileCount: number
  findings: { change: 'added' | 'removed'; finding: StaticScanReport['findings'][number] }[]
  findingCount: number
}

export type RiskCategory = 'credentials' | 'prompt-injection' | 'execution' | 'network' | 'file-write' | 'file-read' | 'other-tools'

export interface SkillRiskReport {
  name: string
  version: number
  source: 'local' | 'github'
  commit: string | null
  target: Platform
  risk: {
    score: number
    level: 'no-findings' | 'low' | 'review' | 'high'
    contributions: { category: RiskCategory; points: number }[]
    files: number
    textScanned: number
    findings: StaticScanReport['findings']
    findingCount: number
  }
  compatibility: Pick<CompatibilityPreview, 'issues' | 'changes'> & { canExport: boolean }
  previousVersion: { version: number; diff: SecurityDiff } | null
}

export type UpdateCheck =
  | { status: 'current'; commit: string }
  | { status: 'available'; previewId: string; currentCommit: string | null; commit: string; source: string; fileCount: number; diff: SecurityDiff }

interface ScanResult {
  skills: DesktopSkill[]
  notices: string[]
  detected: Platform[]
}

export interface EditorDraft {
  active: number
  source: string
}

export function desktopError(error: unknown, fallback: string): string {
  return typeof error === 'string' && error ? error : fallback
}

const skillLabels = (skill: DesktopSkill): DesktopSkill => ({
  ...skill,
  platforms: skill.platforms?.map(key => platformNames[key as Platform] ?? key),
})

const labelScan = (result: ScanResult) => ({ ...result, skills: result.skills.map(skillLabels) })

export const desktop = {
  locations: () => invoke<{ path: string; platforms: Platform[] }[]>('hub_locations'),
  scan: async (path?: string) => labelScan(await invoke<ScanResult>('hub_scan', { path: path ?? null })),
  startWatch: async (path?: string) => {
    const result = await invoke<{ token: string; scan: ScanResult }>('hub_watch_start', { path: path ?? null })
    return { token: result.token, scan: labelScan(result.scan) }
  },
  pollWatch: async (token: string) => {
    const scan = await invoke<ScanResult | null>('hub_watch_poll', { token })
    return scan ? labelScan(scan) : null
  },
  stopWatch: (token: string) => invoke<void>('hub_watch_stop', { token }),
  loadEditor: async (skillId: number) => (await invoke<{ draft: EditorDraft }>('hub_editor_load', { skillId })).draft,
  saveEditor: (skillId: number, active: number, source: string) => invoke<void>('hub_editor_save', { skillId, active, source }),
  previewGitHub: (url: string) => invoke<DesktopSkill>('hub_github_preview', { url }),
  import: (skill: DesktopSkill) => {
    if (skill.previewId) return invoke<number>('hub_import', { request: { kind: 'github', preview: skill.previewId } })
    if (skill.localFolder) return invoke<number>('hub_import', { request: { kind: 'local', folder: skill.localFolder } })
    throw new Error('No native import source')
  },
  library: (archived = false) => invoke<DesktopSkill[]>('hub_library', { archived }),
  archive: (skillId: number, archived: boolean) => invoke<void>('hub_archive', { skillId, archived }),
  lastScan: () => invoke<DesktopSkill[] | null>('hub_last_scan'),
  skill: (skillId: number) => invoke<DesktopSkill>('hub_skill', { skillId }),
  skillReport: (skillId: number, target: Platform) =>
    invoke<SkillRiskReport>('hub_skill_report', { skillId, target }),
  compatibilityPreview: (skillId: number, target: Platform) =>
    invoke<CompatibilityPreview>('hub_compatibility_preview', { skillId, target }),
  compatibilityExport: (skillId: number, version: number, target: Platform, folder: string) =>
    invoke<string>('hub_compatibility_export', { skillId, version, target, folder }),
  staticScan: async (skillId: number) => (await invoke<{ report: StaticScanReport }>('hub_static_scan', { skillId })).report,
  classify: async (skillId: number, organization: SkillOrganization) => (await invoke<{ organization: SkillOrganization }>('hub_classify', { skillId, request: { organization } })).organization,
  dependencies: async (skillId: number) => (await invoke<{ issues: DependencyIssue[] }>('hub_dependencies', { skillId })).issues,
  profiles: () => invoke<{ profiles: WorkProfile[]; lastApplied: number | null }>('hub_profiles'),
  saveProfile: async (request: { id?: number; revision?: number; name: string; selection: ProfileSelection }) => (await invoke<{ profile: WorkProfile }>('hub_profile_save', { request })).profile,
  previewProfile: (profileId: number, revision: number) => invoke<{ previewId: string; skills: ProfileSkill[] }>('hub_profile_preview', { profileId, revision }),
  applyProfile: (previewId: string) => invoke<{ skills: ProfileSkill[]; recorded: boolean }>('hub_profile_apply', { previewId }),
  target: (skillId: number, target: TargetRequest) => invoke<TargetView>('hub_target', { skillId, target }),
  manage: (skillId: number, target: TargetRequest, request: ManageRequest) => invoke<TargetView>('hub_manage', { skillId, target, request }),
  previewSync: (skillId: number, request: SyncRequest) => invoke<SyncPreview>('hub_sync_preview', { skillId, request }),
  applySync: async (previewId: string) => (await invoke<{ targets: SyncTarget[] }>('hub_sync_apply', { previewId })).targets,
  history: async (skillId: number) => (await invoke<{ history: VersionHistory }>('hub_version_history', { skillId })).history,
  rollback: async (skillId: number, active: number | null, versionId: number) =>
    (await invoke<{ history: VersionHistory }>('hub_version_rollback', { skillId, active, versionId })).history,
  versionDiff: async (skillId: number, baseVersion: number, targetVersion: number) =>
    (await invoke<{ diff: SecurityDiff }>('hub_version_diff', { skillId, baseVersion, targetVersion })).diff,
  checkUpdate: (skillId: number) => invoke<UpdateCheck>('hub_update_check', { skillId }),
  applyUpdate: async (previewId: string) => (await invoke<{ history: VersionHistory }>('hub_update_apply', { previewId })).history,
}
