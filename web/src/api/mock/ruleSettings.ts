import type { ProjectRule, ProjectRuleSetting, ProjectRuleState, ProjectRules, Rule, RuleProfileDetail, RuleProfileSummary, RuleSetBy, RuleSettingChange, Severity, SondaTomlRules } from '../types'

/** Whether an entry of the repository's `[[rules.ignore]]` names the rule, by id or by a prefix and `*`. */
function ignoresRule(toml: SondaTomlRules | null | undefined, rule: string): boolean {
  const names = (x: string) => (x.endsWith('*') ? rule.startsWith(x.slice(0, -1)) : x === rule)
  return (toml?.ignore ?? []).some((i) => i.rules.some(names))
}

/** The repositories' `[rules]`, as their latest analyses recorded them; null when unknown. */
const SONDA_TOML: Record<string, SondaTomlRules | null> = {
  'payments-platform': {
    disabled: ['go/unchecked-error'],
    enabled: ['rust/undocumented-unsafe'],
    severity: { 'py/broad-except': 'minor' },
    ignore: [{ paths: ['db/legacy/**', '**/*_generated.py'], rules: ['py/broad-except'] }],
  },
  // Scanned with a sonda that didn't send them.
  'billing-service': null,
}

const TOML_CHANGES: Record<string, ProjectRules['tomlChanges']> = {
  'payments-platform': [
    { analysisId: 911, sha: '5d0a6e2b13', at: '2026-11-02T10:00:00Z', rule: 'py/broad-except', change: 'ignored' },
    { analysisId: 909, sha: '3f1c2a7d9e', at: '2026-10-28T10:00:00Z', rule: 'go/unchecked-error', change: 'disabled' },
    { analysisId: 905, sha: '8b2e44c1aa', at: '2026-10-20T10:00:00Z', rule: 'rust/undocumented-unsafe', change: 'enabled' },
  ],
}

type ProfileRule = { on: boolean; severity: Severity | null; change: RuleSettingChange }
type MockProfile = { id: number; name: string; builtin: boolean; rules: Map<string, ProfileRule> }

type OwnRule = { on: boolean; change: RuleSettingChange }

/** What a repository's sonda.toml makes of a rule, or its default. */
function scannerSetting(rule: Rule, toml: SondaTomlRules | null): [boolean, RuleSetBy] {
  if (toml?.disabled.includes(rule.id)) return [false, 'sonda_toml']
  if (toml?.enabled.includes(rule.id)) return [true, 'sonda_toml']
  return [rule.onByDefault, 'default']
}

/** The server's setting: the project's own, else its profile's. */
function serverSetting(mine: OwnRule | undefined, inProfile: ProfileRule | undefined) {
  if (mine) return { on: mine.on, by: 'project' as const, change: mine.change }
  if (inProfile) return { on: inProfile.on, by: 'profile' as const, change: inProfile.change }
  return null
}

/** The severity in force, the profile's over sonda.toml's. */
function severitySetting(inProfile: Severity | null, inToml: Severity | null): [Severity, 'profile' | 'sonda_toml'] | [null, null] {
  if (inProfile) return [inProfile, 'profile']
  if (inToml) return [inToml, 'sonda_toml']
  return [null, null]
}

function projectSettingOf(mine: OwnRule | undefined): 'on' | 'off' | null {
  if (!mine) return null
  return mine.on ? 'on' : 'off'
}

type RuleSettingsStore = {
  profiles: MockProfile[]
  defaultId: number
  chosen: Map<string, number>
  own: Map<string, Map<string, OwnRule>>
}

type RuleSettingsContext = {
  store: RuleSettingsStore
  change: (by: string, note?: string) => RuleSettingChange
  checkNote: (note?: string) => void
  profileOf: (project: string) => MockProfile
  ruleState: (rule: Rule, project: string) => ProjectRuleState
  off: (rule: string, project: string) => boolean
  editableDefault: () => MockProfile
}

function createRuleSettingsContext(): RuleSettingsContext {
  const store: RuleSettingsStore = {
    profiles: [{ id: 1, name: 'sonda way', builtin: true, rules: new Map() }],
    defaultId: 1,
    chosen: new Map(),
    own: new Map(),
  }
  const change = (by: string, note?: string): RuleSettingChange => ({ note: note?.trim() || null, changedBy: by, changedAt: new Date().toISOString() })
  const checkNote = (note?: string) => {
    if (note && note.trim().length > 500) throw new Error('a note has at most 500 characters')
  }
  const profileOf = (project: string): MockProfile => {
    const profile = store.profiles.find((item) => item.id === (store.chosen.get(project) ?? store.defaultId))
    if (!profile) throw new Error('the selected rule profile is unavailable')
    return profile
  }
  const ruleState = (rule: Rule, project: string): ProjectRuleState => {
    const toml = SONDA_TOML[project] ?? null
    const [scannerOn, scannerBy] = scannerSetting(rule, toml)
    const mine = store.own.get(project)?.get(rule.id)
    const inProfile = profileOf(project).rules.get(rule.id)
    const server = serverSetting(mine, inProfile)
    const tomlSeverity = toml?.severity[rule.id] && toml.severity[rule.id] !== rule.severity ? toml.severity[rule.id] : null
    const [severity, severityBy] = severitySetting(inProfile?.severity ?? null, tomlSeverity ?? null)
    const base = { severity, severityBy, projectSetting: projectSettingOf(mine) }
    const applied = toml !== null
    if (server?.on && !applied && !scannerOn) return { ...base, on: false, setBy: scannerBy, change: server.change, conflict: true }
    if (server) return { ...base, on: server.on, setBy: server.by, change: server.change, conflict: false }
    return { ...base, on: scannerOn, setBy: scannerBy, change: null, conflict: false }
  }
  const off = (rule: string, project: string): boolean => {
    const mine = store.own.get(project)?.get(rule)
    if (mine) return !mine.on
    const inProfile = profileOf(project).rules.get(rule)
    return inProfile ? !inProfile.on : false
  }
  const editableDefault = (): MockProfile => {
    const current = store.profiles.find((item) => item.id === store.defaultId)
    if (!current) throw new Error('the default rule profile is unavailable')
    if (!current.builtin) return current
    let profile = store.profiles.find((item) => item.name === 'Server settings')
    if (!profile) {
      profile = { id: Math.max(...store.profiles.map((item) => item.id)) + 1, name: 'Server settings', builtin: false, rules: new Map() }
      store.profiles.push(profile)
    }
    store.defaultId = profile.id
    return profile
  }
  return { store, change, checkNote, profileOf, ruleState, off, editableDefault }
}

function catalogSettingApi(context: RuleSettingsContext) {
  const { store, ruleState, off } = context
  return {
    off,
    withSettings(rules: Rule[], projects: string[]): Rule[] {
      const defaultProfile = store.profiles.find((profile) => profile.id === store.defaultId)
      return rules.map((rule) => {
        const counts = { sondaToml: 0, server: 0 }
        for (const project of projects) {
          const setting = ruleState(rule, project)
          if (setting.on) continue
          if (setting.setBy === 'sonda_toml') counts.sondaToml++
          if (setting.setBy === 'profile' || setting.setBy === 'project') counts.server++
        }
        const inDefault = defaultProfile?.rules.get(rule.id)
        const inProfiles = store.profiles.flatMap((profile) => {
          const setting = profile.rules.get(rule.id)
          return setting ? [{ id: profile.id, name: profile.name, on: setting.on, severity: setting.severity }] : []
        })
        return {
          ...rule,
          serverOff: inDefault && !inDefault.on ? inDefault.change : null,
          inProfiles,
          offIn: counts.sondaToml + counts.server ? counts : null,
          ignoredIn: projects.filter((project) => ignoresRule(SONDA_TOML[project], rule.id)).length,
        }
      })
    },
  }
}

function projectSettingApi(context: RuleSettingsContext) {
  const { store, profileOf, ruleState, off } = context
  return {
    projectRules(project: string, languages: string[], rules: Rule[], openIssues: { project: string; rule: string }[]): ProjectRules {
      const profile = profileOf(project)
      const relevant: ProjectRule[] = rules
        .filter((rule) => rule.languages.some((language) => languages.includes(language)))
        .map((rule) => {
          const found = openIssues.filter((issue) => issue.project === project && issue.rule === rule.id).length
          const hidden = off(rule.id, project)
          const { serverOff: _serverOff, inProfiles: _inProfiles, offIn: _offIn, ignoredIn: _ignoredIn, openIssues: _openIssues, projects: _projects, ...info } = rule
          return { ...info, state: ruleState(rule, project), openIssues: hidden ? 0 : found, hiddenIssues: hidden ? found : 0 }
        })
      return {
        project,
        mainBranch: 'main',
        profile: { id: profile.id, name: profile.name, isDefault: profile.id === store.defaultId, chosen: store.chosen.has(project) },
        profileApplied: project in SONDA_TOML ? SONDA_TOML[project] !== null : null,
        sondaToml: SONDA_TOML[project] ?? null,
        languages,
        rules: relevant,
        tomlChanges: TOML_CHANGES[project] ?? [],
      }
    },
  }
}

function profileSummaries(context: RuleSettingsContext, projects: string[]): RuleProfileSummary[] {
  const { store, profileOf } = context
  return store.profiles
    .map((profile) => ({ id: profile.id, name: profile.name, builtin: profile.builtin, isDefault: profile.id === store.defaultId, rules: profile.rules.size, projects: projects.filter((key) => profileOf(key).id === profile.id) }))
    .sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.name.localeCompare(b.name))
}

function profileQueryApi(context: RuleSettingsContext) {
  const { store } = context
  return {
    profiles: (projects: string[]): RuleProfileSummary[] => profileSummaries(context, projects),
    profileDetail(id: number, projects: string[], names: Map<string, string>): RuleProfileDetail {
      const summary = profileSummaries(context, projects).find((item) => item.id === id)
      const profile = store.profiles.find((item) => item.id === id)
      if (!summary || !profile) throw new Error('not found')
      const rulesSet = [...profile.rules.entries()]
        .map(([rule, setting]) => ({ rule, name: names.get(rule) ?? null, on: setting.on, severity: setting.severity, change: setting.change }))
        .sort((a, b) => a.rule.localeCompare(b.rule))
      return { ...summary, rulesSet }
    },
  }
}

function profileMutationApi(context: RuleSettingsContext) {
  const { store, change, checkNote, editableDefault } = context
  return {
    turnOff(rule: string, by: string, note?: string): void {
      checkNote(note)
      editableDefault().rules.set(rule, { on: false, severity: null, change: change(by, note) })
    },
    turnBackOn(rule: string, note?: string): void {
      checkNote(note)
      editableDefault().rules.delete(rule)
    },
    setProject(project: string, rule: string, setting: ProjectRuleSetting, by: string, note?: string): void {
      checkNote(note)
      if (!['on', 'off', 'inherit'].includes(setting)) throw new Error('state is on, off or inherit')
      const rules = store.own.get(project) ?? new Map()
      store.own.set(project, rules)
      if (setting === 'inherit') rules.delete(rule)
      else rules.set(rule, { on: setting === 'on', change: change(by, note) })
    },
    createProfile(name: string, _by: string, copyFrom?: number): { id: number; name: string } {
      const trimmed = name.trim()
      if (!trimmed || trimmed.length > 100) throw new Error("a profile's name has 1-100 characters")
      if (store.profiles.some((profile) => profile.name === trimmed)) throw new Error(`a profile named "${trimmed}" exists`)
      const from = copyFrom === undefined ? undefined : store.profiles.find((profile) => profile.id === copyFrom)
      if (copyFrom !== undefined && !from) throw new Error(`no profile ${copyFrom} to copy`)
      const profile: MockProfile = { id: Math.max(...store.profiles.map((item) => item.id)) + 1, name: trimmed, builtin: false, rules: new Map(from?.rules ?? []) }
      store.profiles.push(profile)
      return { id: profile.id, name: profile.name }
    },
    updateProfile(id: number, patch: { name?: string; isDefault?: true }): void {
      const profile = store.profiles.find((item) => item.id === id)
      if (!profile) throw new Error('not found')
      if (patch.name !== undefined) {
        if (profile.builtin) throw new Error("sonda way can't be renamed")
        const name = patch.name.trim()
        if (!name || name.length > 100) throw new Error("a profile's name has 1-100 characters")
        if (store.profiles.some((item) => item.id !== id && item.name === name)) throw new Error(`a profile named "${name}" exists`)
        profile.name = name
      }
      if (patch.isDefault) store.defaultId = id
    },
    deleteProfile(id: number): void {
      const profile = store.profiles.find((item) => item.id === id)
      if (!profile) throw new Error('not found')
      if (profile.builtin || id === store.defaultId) throw new Error("sonda way and the default profile can't be deleted")
      const users = [...store.chosen.entries()].filter(([, value]) => value === id).map(([key]) => key)
      if (users.length) throw new Error(`projects use this profile: ${users.toSorted((a, b) => a.localeCompare(b)).join(', ')}`)
      store.profiles.splice(store.profiles.indexOf(profile), 1)
    },
    setProfileRule(id: number, rule: string, setting: ProjectRuleSetting, by: string, severity?: Severity | null, note?: string): void {
      checkNote(note)
      const profile = store.profiles.find((item) => item.id === id)
      if (!profile) throw new Error('not found')
      if (profile.builtin) throw new Error("sonda way is the catalog's defaults and can't change; copy it")
      if (!['on', 'off', 'inherit'].includes(setting)) throw new Error('state is on, off or inherit')
      if (setting === 'inherit') profile.rules.delete(rule)
      else profile.rules.set(rule, { on: setting === 'on', severity: severity ?? null, change: change(by, note) })
    },
    setProjectProfile(project: string, profile: number | null): void {
      if (profile === null) store.chosen.delete(project)
      else if (store.profiles.some((item) => item.id === profile)) store.chosen.set(project, profile)
      else throw new Error(`no profile ${profile}`)
    },
  }
}

/** Rule profiles and settings on the mock server, deciding states as the server does (ADR-0016, ADR-0018). */
export function mockRuleSettings() {
  const context = createRuleSettingsContext()
  return {
    ...catalogSettingApi(context),
    ...projectSettingApi(context),
    ...profileQueryApi(context),
    ...profileMutationApi(context),
  }
}
