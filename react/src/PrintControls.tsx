import { corners, MIN_TEXT_SIZE, palettes, roses, type Corner, type MapStyle, type PrintOptions } from './printOptions'

function Placement({ value, onChange }: { value: Corner | 'custom'; onChange: (corner: Corner) => void }) {
  return (
    <label className="field">
      <span>Position</span>
      <select value={value} onChange={e => onChange(e.target.value as Corner)}>
        {value === 'custom' && <option value="custom" disabled>Custom</option>}
        {Object.entries(corners).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
      </select>
    </label>
  )
}

function Slider({ label, value, min, max, onChange }: {
  label: string
  value: number
  min: number
  max: number
  onChange: (value: number) => void
}) {
  return (
    <label className="print-slider">
      <span>{label}</span>
      <input type="range" min={min} max={max} step={5} value={value}
        onChange={e => onChange(e.target.valueAsNumber)} />
      <output>{value}%</output>
    </label>
  )
}

export default function PrintControls({ print, onChange, children }: {
  children: React.ReactNode
  print: PrintOptions
  onChange: (next: PrintOptions) => void
}) {
  function update(patch: Partial<PrintOptions>) {
    const next = { ...print, ...patch }
    if (next.roseCorner === next.textCorner) {
      if (patch.roseCorner) next.textCorner = print.roseCorner
      else next.roseCorner = print.textCorner
    }
    if (patch.roseCorner || patch.textCorner) {
      next.positions = { ...print.positions }
      if (patch.roseCorner) delete next.positions.rose
      if (patch.textCorner) {
        delete next.positions.title
        delete next.positions.subtitle
        delete next.positions.mileage
      }
    }
    onChange(next)
  }
  const { positions, labels } = print
  const customText = positions.title || positions.subtitle || positions.mileage
  function changeLabel(id: string, patch: { text?: string; size?: number }) {
    update({ labels: labels.map(label => label.id === id ? { ...label, ...patch } : label) })
  }
  return (
    <>
      <fieldset>
        <legend>Background</legend>
        <div className="style-picker segmented">
          <button type="button" aria-pressed={print.style === 'solid'}
            onClick={() => update({ style: 'solid' })}>Solid</button>
          {(Object.keys(palettes) as MapStyle[]).map(key => {
            const p = palettes[key]
            return (
              <button key={key} type="button" aria-pressed={print.style === key}
                onClick={() => update({ style: key })}>
                <span aria-hidden="true" style={{
                  background: `linear-gradient(128deg, transparent 35%, ${p.major} 36% 40%, transparent 41%),
                    linear-gradient(26deg, ${p.park} 32%, ${p.paper} 33% 60%, ${p.water} 61%)`,
                }} />
                {p.name}
              </button>
            )
          })}
        </div>
        {print.style === 'solid' ? children : (
          <Slider label="Map strength" value={print.strength} min={10} max={100}
            onChange={strength => update({ strength })} />
        )}
        <p className="hint">Map styles load the visible area from <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">OpenStreetMap</a>. Tracks stay on your device.</p>
      </fieldset>
      <fieldset>
        <legend>Lettering</legend>
        <p className="hint">Drag text and the compass on the map to place them. Use the arrow keys for fine adjustments.</p>
        <label className="field">
          <span>Title</span>
          <input value={print.title} placeholder="Place or route" maxLength={60}
            onChange={e => update({ title: e.target.value })} />
        </label>
        <label className="field">
          <span>Subtitle</span>
          <input value={print.subtitle} placeholder="Dates or dedication" maxLength={80}
            onChange={e => update({ subtitle: e.target.value })} />
        </label>
        <div className="checks">
          <label>
            <input type="checkbox" checked={print.showMileage}
              onChange={e => update({ showMileage: e.target.checked })} />
            Show mileage in view
          </label>
        </div>
        {print.showMileage && (
          <p className="hint">Adds the distance inside the crop across all included tracks. Each pass counts.</p>
        )}
        {labels.map((label, index) => (
          <div key={label.id} className="field">
            <span>Text {index + 1}</span>
            <div className="label-row">
              <input value={label.text} aria-label={`Text ${index + 1}`} maxLength={100}
                placeholder="Enter a label"
                onChange={e => changeLabel(label.id, { text: e.target.value })} />
              <button type="button" className="view-copy-btn" aria-label={`Remove text ${index + 1}`}
                onClick={() => {
                  const remaining = { ...positions }
                  delete remaining[`label-${label.id}`]
                  update({ positions: remaining, labels: labels.filter(item => item.id !== label.id) })
                }}>Remove</button>
            </div>
            <Slider label="Label size" value={label.size} min={MIN_TEXT_SIZE} max={200}
              onChange={size => changeLabel(label.id, { size })} />
          </div>
        ))}
        <div className="label-row">
          <button type="button" className="view-copy-btn" onClick={() => {
            const label = { id: crypto.randomUUID(), text: '', size: 100 }
            update({ labels: [...labels, label] })
          }}>+ Add text</button>
          {Object.keys(positions).length > 0 && (
            <button type="button" className="view-copy-btn" onClick={() => update({ positions: {} })}>
              Reset positions
            </button>
          )}
        </div>
        {(print.title || print.subtitle || print.showMileage || labels.length > 0) && (
          <>
            <div className="grid2">
              <label className="field">
                <span>Typeface</span>
                <select value={print.font} onChange={e => update({ font: e.target.value as PrintOptions['font'] })}>
                  <option value="serif">Serif</option>
                  <option value="sans">Sans serif</option>
                </select>
              </label>
              {(print.title || print.subtitle || print.showMileage) && (
                <Placement value={customText ? 'custom' : print.textCorner} onChange={textCorner => update({ textCorner })} />
              )}
            </div>
            {(print.title || print.subtitle || print.showMileage) && (
              <Slider label="Text size" value={print.textSize} min={MIN_TEXT_SIZE} max={150}
                onChange={textSize => update({ textSize })} />
            )}
          </>
        )}
      </fieldset>
      <fieldset>
        <legend>Compass rose</legend>
        <div className="segmented rose-picker">
          {(Object.keys(roses) as PrintOptions['rose'][]).map(rose => (
            <button type="button" key={rose} aria-pressed={print.rose === rose}
              onClick={() => update({ rose })}>{roses[rose]}</button>
          ))}
        </div>
        {print.rose !== 'none' && (
          <>
            <label className="field">
              <span>Inscription</span>
              <input value={print.inscription} placeholder="Words around the dial" maxLength={32}
                onChange={e => update({ inscription: e.target.value })} />
            </label>
            <Placement value={positions.rose ? 'custom' : print.roseCorner} onChange={roseCorner => update({ roseCorner })} />
            <Slider label="Dial size" value={print.roseSize} min={70} max={140}
              onChange={roseSize => update({ roseSize })} />
            <div className="checks">
              <label>
                <input type="checkbox" checked={print.coordinates}
                  onChange={e => update({ coordinates: e.target.checked })} />
                Show center coordinates
              </label>
            </div>
          </>
        )}
      </fieldset>
    </>
  )
}
