interface SpeedSparklineProps {
  points: number[];
  height?: number;
}

export function SpeedSparkline({ points, height = 38 }: SpeedSparklineProps) {
  const width = 220;
  const data = points.length >= 2 ? points : [0, ...points, 0];
  const max = Math.max(...data, 1);

  const coords = data.map((val, idx) => {
    const x = (idx / Math.max(1, data.length - 1)) * width;
    const y = height - 3 - (val / max) * (height - 7);
    return { x, y };
  });

  const linePath = coords
    .map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
    .join(" ");
  const areaPath = `${linePath} L${width},${height} L0,${height} Z`;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className="w-full h-[38px] overflow-visible"
      aria-label="Courbe de débit en temps réel"
    >
      <defs>
        <linearGradient id="cargaisonSpark" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#5e6ad2" stopOpacity="0.32" />
          <stop offset="100%" stopColor="#5e6ad2" stopOpacity="0.0" />
        </linearGradient>
      </defs>
      <path d={areaPath} fill="url(#cargaisonSpark)" />
      <path
        d={linePath}
        fill="none"
        stroke="#828fff"
        strokeWidth="1.6"
        strokeLinejoin="round"
        strokeLinecap="round"
      />
    </svg>
  );
}
