#!/usr/bin/env bash
# Optional contact sheet for the CPU captures from run.sh. Run from repo root.
set -euo pipefail
case "${1:-fixed}" in
    fixed) output=target/design-audit ;;
    system) output=target/design-audit-system ;;
    *) echo "Usage: $0 [fixed|system]" >&2; exit 2 ;;
esac
cd "$output"
mkdir -p preview
for mode in Light Dark; do
    for density in Compact Standard Comfortable; do
        magick mogrify -limit thread 1 -path preview -format png "$mode-$density-"*.pam
    done
done
cat > review.html <<'HTML'
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Default layout audit</title>
<style>
*{box-sizing:border-box}
body{margin:0 auto;padding:24px;max-width:1260px;background:#e6e9ed;color:#242b33;font:15px system-ui}
body.dark{background:#24272c;color:#f5f6f7}
header,.samples{display:flex;flex-wrap:wrap;gap:14px}
header{position:sticky;top:0;background:inherit;padding:12px 0;border-bottom:1px solid #89939d}
select{font:inherit;padding:4px}
h1,h2{letter-spacing:-.03em}
h2{margin:32px 0 8px}
figure{margin:0;max-width:100%;overflow:auto}
figcaption{padding:0 0 6px;font-weight:600}
img{display:block}
</style>
<h1>Default layout audit</h1>
<header>
<label>Palette <select id="mode"><option>Light</option><option>Dark</option></select></label>
<label>Density <select id="density"><option>Compact</option><option selected>Standard</option><option>Comfortable</option></select></label>
<label>Display scale <select id="scale"><option value="0.75">75%</option><option value="1" selected>100%</option><option value="1.25">125%</option><option value="1.5">150%</option><option value="2">200%</option></select></label>
<label>Application viewport <select><option>normal</option><option>small</option><option>zoom</option><option>wide</option></select></label>
</header>
<main></main>
<script>
const main = document.querySelector('main');
function section(title, note, prefix, samples) {
  const h = document.createElement('h2'), p = document.createElement('p'), list = document.createElement('div');
  h.textContent = title;
  p.textContent = note;
  list.className = 'samples';
  main.append(h, p, list);
  for (const [file, label] of Object.entries(samples)) {
    const figure = document.createElement('figure'), caption = document.createElement('figcaption');
    const image = new Image();
    caption.textContent = label;
    image.alt = label;
    image.src = 'preview/' + prefix + file + '.png';
    figure.append(caption, image);
    list.append(figure);
  }
}
function refresh() {
  const [mode, density, scale, size] = Array.from(document.querySelectorAll('select'), s => s.value);
  const base = mode + '-' + density + '-', prefix = base + scale + '-';
  document.body.classList.toggle('dark', mode === 'Dark');
  main.replaceChildren();
  section('Text alignment', 'The label and button use the same text. Compare the first line and the available height.', prefix,
    {row:'Row',wrap:'Wrap',grid:'Fixed tracks',equal:'Equal tracks',form:'Form with direct children','wrapped-label':'Grid with a container around the label',stretch:'Stretched row',multiline:'Grid with a second line'});
  section('Wrapping after a font change', '250 logical pixels at 125% display scale. The last sample must restore the first.', base,
    {'flow-body-250':'Body', 'flow-mono-250':'Monospace', 'flow-restored-250':'Restored body'});
  section('Focus clearance', 'Each sample has focus. The pressed button also holds pointer capture. Check both ends of the text, accents, descenders and the remove icon.', prefix,
    {selectable:'SelectableText',link:'Link',crumb:'Breadcrumb',button:'Button',inline:'InlineText',chip:'Removable chip',toggle:'Toggle',checkbox:'Checkbox',checked:'Checked checkbox',segments:'Selected segment',middle:'Middle segment',minimum:'Minimum',maximum:'Vertical maximum',range:'Range endpoints',knob:'Knob',pressed:'Pressed button',horizontal:'Horizontal slider',vertical:'Vertical slider',fader:'Fader','text-field':'TextField'});
  section('Spacing', 'Captured at 100% in every density. Compare the left edge and the space above Edit.', base,
    {'column-default':'Column','wrapped-default':'Wrapping toolbar','region-default':'RegionLayout','zero-default':'Explicit zero gap','group-default':'Group','scroll-default':'ScrollArea','page-default':'ContentMargin','tabs-default':'Tabs','tab-page-default':'Tabs with ContentMargin'});
  section('Focus in context', 'Compare the same composition before and after focus.', prefix,
    {rest:'Rest',text:'SelectableText focused',link:'Link focused'});
  const views = {settings:'Settings',error:'Focused error',validation:'Focused warning and unfocused messages',toolbar:'Toolbar',master:'Master and detail',
    files:'File browser',empty:'Empty directory',properties:'Properties',dashboard:'Dashboard',editor:'Editor',compact:'Compact controls',plot:'Plot and notification',menu:'Recent items menu'};
  section('Application layouts', 'Standard density at 100% display scale. Zoom uses 125% UI zoom in the small viewport.',
    mode + '-Standard-ref-', Object.fromEntries(Object.entries(views).map(([id,title]) => [id + '-' + size, title])));
}
document.querySelector('header').addEventListener('change',refresh);
refresh();
</script>
</html>
HTML
