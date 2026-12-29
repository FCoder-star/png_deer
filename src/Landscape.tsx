import { memo } from "react";

// The two banks stretch with the panel. Keep the light source circular in CSS.
function Grove({ count, scale }: { count: number; scale: number }) {
  return Array.from({ length: count }, (_, i) => {
    const x = (i * 238) / count;
    const height =
      scale * (0.36 + 0.64 * Math.sin(i * 17.1 + 4) ** 2) * (1 - x / 280);
    return (
      <use
        key={i}
        href="#fir"
        transform={`translate(${x} ${224 + x * 0.148 + 3 * Math.cos(i * 0.4)}) scale(${height})`}
      />
    );
  });
}

export default memo(function Landscape() {
  return (
    <div className="landscape" aria-hidden="true">
      <span className="sunrise" />
      <svg viewBox="0 0 900 340" preserveAspectRatio="none">
        <defs>
          <linearGradient id="lake" x2="0" y2="1">
            <stop stopColor="#ffe3cc" />
            <stop offset="1" stopColor="#b0afe5" />
          </linearGradient>
          <linearGradient id="haze">
            <stop stopColor="#fff" stopOpacity="0" />
            <stop offset=".36" stopColor="#fff3ef" stopOpacity=".97" />
            <stop offset=".64" stopColor="#fff3ef" stopOpacity=".97" />
            <stop offset="1" stopColor="#fff" stopOpacity="0" />
          </linearGradient>
          <path
            id="fir"
            d="M0-98L-6-72-3-73-11-55-6-57-16-36-9-38-21-13-2-17-2 3H2V-17L21-13 9-38 16-36 6-57 11-55 3-73 6-72Z"
          />
        </defs>
        <path
          fill="#f5c6c9"
          d="M0 131L56 111 84 117 127 91 167 116 185 115 278 169 352 154 506 182 621 155 706 115 728 121 780 88 823 106 900 58V293H0Z"
        />
        <path
          fill="#d6b3d8"
          d="M0 95L87 159 113 148 197 180 252 171 427 218 658 183 712 151 735 157 814 128 845 132 900 105V286H0Z"
        />
        <path
          fill="#a49ace"
          d="M0 146Q47 145 117 190T287 223L489 255 719 213Q826 163 900 168V285H0Z"
        />
        <path fill="url(#lake)" d="M0 241H900V340H0Z" />
        <g fill="#7775ae">
          <Grove count={38} scale={0.6} />
          <g transform="translate(900 -12) scale(-1 1)">
            <Grove count={41} scale={0.8} />
          </g>
        </g>
        <path
          fill="#7775ae"
          d="M0 213Q129 242 210 247L308 268 0 284ZM900 202L732 244 610 264 900 273Z"
        />
        <g fill="#414780">
          <use href="#fir" transform="translate(17 276) scale(1.57)" />
          <use href="#fir" transform="translate(60 294) scale(1.29)" />
          <use href="#fir" transform="translate(88 294) scale(.87)" />
          <use href="#fir" transform="translate(878 292) scale(1.78)" />
          <use href="#fir" transform="translate(830 300) scale(1.25)" />
          <use href="#fir" transform="translate(799 294) scale(.81)" />
          <path d="M0 239Q91 278 194 292L260 305 0 311ZM900 238Q825 281 678 297L900 309Z" />
        </g>
        <path fill="url(#haze)" d="M0 0H900V340H0Z" />
        <path
          fill="none"
          stroke="#fff"
          strokeWidth="2"
          opacity=".85"
          strokeLinecap="round"
          d="M31 316h155m-72 11h110m-9-15h40m400 10h130m-38-9h137M205 279h84m421-5h56"
        />
        <path
          fill="none"
          stroke="#705a99"
          strokeWidth="1.8"
          strokeLinecap="round"
          d="M174 62q7 0 11 5 4-8 13-9m10 24q5 0 8 4 3-6 9-6m-75 4q4 0 7 3 2-5 7-6"
        />
      </svg>
    </div>
  );
});
