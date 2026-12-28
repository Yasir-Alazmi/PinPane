<script lang="ts">
  // A still drawing of quick/Wheel.svelte with a PDF in it, so it follows the theme and needs no picture file.
  const C = 170;
  const LABELS: Array<[string, number]> = [
    ['PNG', 45],
    ['JPG', 90],
    ['WebP', 135],
    ['Word', 225],
    ['MD', 270],
    ['TXT', 315],
  ];
  const BORDERS = [22.5, 67.5, 112.5, 157.5, 202.5, 247.5, 292.5, 337.5];

  function at(radius: number, degrees: number): string {
    const angle = (degrees * Math.PI) / 180;
    return `${(C + radius * Math.sin(angle)).toFixed(1)} ${(C - radius * Math.cos(angle)).toFixed(1)}`;
  }
</script>

<svg viewBox="0 0 340 340" class="w-full max-w-52" aria-hidden="true">
  <circle cx={C} cy={C} r="165" fill="var(--pin-chrome)" stroke="var(--pin-border)" />
  <path
    d="M{at(98, 70)}L{at(158, 70)}A158 158 0 0 1 {at(158, 110)}L{at(98, 110)}A98 98 0 0 0 {at(98, 70)}Z"
    fill="var(--pin-accent-soft)"
    stroke="var(--pin-accent-border)"
    stroke-linejoin="round"
  />
  <circle cx={C} cy={C} r="94" fill="var(--pin-surface)" stroke="var(--pin-border)" />
  {#each BORDERS as side (side)}
    <path d="M{at(108, side)}L{at(151, side)}" stroke="var(--pin-border)" />
  {/each}
  {#each LABELS as [label, angle] (label)}
    {@const [x, y] = at(129.5, angle).split(' ').map(Number)}
    <text
      {x}
      y={y + 6}
      text-anchor="middle"
      font-size="17"
      font-weight="600"
      fill={label === 'JPG' ? 'var(--pin-accent-text)' : 'var(--pin-text)'}>{label}</text
    >
  {/each}
  <g fill="none" stroke="var(--pin-text-muted)" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
    <path d="M162 32.5l16 16m0-16l-16 16" />
    <path d="M160 293.5h20M166 293.5v-4h8v4M162.5 293.5l1.2 16h12.6l1.2-16" />
  </g>
  <rect x="140" y="128" width="60" height="76" rx="6" fill="var(--pin-canvas)" stroke="var(--pin-border)" />
  <text x={C} y="173" text-anchor="middle" font-size="17" font-weight="700" fill="var(--pin-accent-text)">PDF</text>
</svg>
