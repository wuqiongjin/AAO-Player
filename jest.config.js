module.exports = {
  preset: 'jest-expo',
  testMatch: ['**/__tests__/**/*.test.[jt]s?(x)', '**/*.test.[jt]s?(x)'],
  moduleNameMapper: {
    '^@/(.*)$': '<rootDir>/src/$1',
    '^aao-engine-bridge$': '<rootDir>/modules/aao-engine-bridge',
  },
  testPathIgnorePatterns: ['/node_modules/', '/android/', '/ios/', '/engine/'],
};
