// The browser half of a DSH plugin. Nothing in this file knows about TPUI.
window.__ModuleLoader__.load({
  id: '@turbopaseo-examples/dsh-notes',
  factory: (require) => {
    const React = require('react')
    const e = React.createElement
    const CSS = [
      '.notes{display:flex;flex-direction:column;gap:12px}',
      '.notes-row{display:flex;align-items:center;gap:8px}',
      '.notes-text{font-size:13px;color:var(--dsw-alias-label-primary)}',
      '.notes-hint{font-size:12px;color:var(--dsw-alias-label-tertiary)}',
    ].join('')

    const call = (method, body) => fetch('/notes', { method, body: body && JSON.stringify(body) })
      .then((response) => {
        if (!response.ok) throw new Error('The notes route answered ' + response.status)
        return response.json()
      })

    const createPage = (t) => function Page() {
      const [notes, setNotes] = React.useState(null)
      const [draft, setDraft] = React.useState('')
      const [error, setError] = React.useState('')
      const run = (request) => request.then((answer) => { setNotes(answer.notes); setError('') }, (cause) => setError(cause.message))
      React.useEffect(() => { run(call('GET')) }, [])
      return e('div', { className: 'notes' },
        e('div', { className: 'notes-row' },
          e('input', { value: draft, placeholder: t('new'), onChange: (event) => setDraft(event.target.value) }),
          e('button', { disabled: !draft, onClick: () => run(call('POST', { text: draft })).then(() => setDraft('')) }, t('add'))),
        error ? e('span', { className: 'notes-hint' }, error) : null,
        notes === null
          ? e('span', { className: 'notes-hint' }, t('loading'))
          : notes.map((note, i) => e('span', { key: i, className: 'notes-text' }, note)),
        e('button', { disabled: !notes || !notes.length, onClick: () => run(call('DELETE')) }, t('clear')))
    }

    const createSettings = (form, t) => function Settings() {
      const snapshot = React.useSyncExternalStore(form.subscribe, form.getSnapshot)
      if (snapshot.status !== 'ready') return e('span', { className: 'notes-hint' }, t('loading'))
      const { limit } = snapshot.value
      return e('div', { className: 'notes-row' },
        e('span', { className: 'notes-text' }, t('limit', { limit })),
        e('button', { disabled: !snapshot.writable, onClick: () => form.set(['limit'], limit + 10) }, t('more')))
    }

    return {
      inject: ['slots', 'configForms', 'locale'],
      apply(ctx) {
        ctx.effect(() => {
          const style = document.createElement('style')
          style.textContent = CSS
          document.head.append(style)
          return () => style.remove()
        }, 'dsh-notes: stylesheet')
        const en = {
          title: 'DSH Notes', new: 'New note', add: 'Add', clear: 'Clear', loading: 'Loading', chip: 'Notes',
          limit: 'Keep at most {limit} notes', more: 'Keep 10 more',
        }
        ctx.effect(() => ctx.locale.register('dsh-notes', { en }), 'dsh-notes: texts')
        const t = ctx.locale.bind('dsh-notes')
        const add = (entry, Component) => ctx.slots.inject(entry.name, () => ctx.slots.register(entry, Component))
        add({ name: 'main', key: 'notes' }, createPage(t))
        add({ name: 'sidebar.panellist', id: 'notes', label: () => t('title') }, () => null)
        add({ name: 'conversation.composer.dock', id: 'notes' }, () => e('span', { className: 'notes-hint' }, t('chip')))
        add({ name: 'plugins.row.config', key: 'dsh-notes#settings' }, createSettings(ctx.configForms.get('dsh-notes'), t))
      },
    }
  },
})
