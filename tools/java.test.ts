import { expect, test } from 'bun:test';
import { javaImage } from '../frontend/src/java';
test('select a compatible egg image and prefer the current one', () => {
  const images = {
    'Java 17': 'host/yolks:java_17',
    'OpenJDK 21': 'host/yolks:java_21',
    'Java 21 custom': 'host/custom:latest',
  };
  expect(javaImage(images, images['Java 17'], 21)).toBe(images['OpenJDK 21']);
  expect(javaImage(images, images['Java 21 custom'], 21)).toBe(images['Java 21 custom']);
  expect(javaImage({}, 'eclipse-temurin:21-jre', 21)).toBe('eclipse-temurin:21-jre');
  expect(javaImage(images, images['Java 17'], 8)).toBeUndefined();
});
test('reject ambiguous versions, misleading paths and inconsistent tags', () => {
  for (const image of ['host/java21/jdk:17', 'host/img:java_210', 'host/img:java_21-jdk17']) {
    expect(javaImage({ 'Java 21': image }, image, 21)).toBeUndefined();
  }
  expect(javaImage({ custom: 'java21.registry.org/img:latest' }, 'other', 21)).toBeUndefined();
});
