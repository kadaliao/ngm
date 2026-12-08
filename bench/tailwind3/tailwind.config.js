/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ["./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: { brand: "#6d5dfc" },
      fontFamily: { display: ['"Avenir Next"', "system-ui", "sans-serif"] },
    },
  },
  plugins: [],
};
